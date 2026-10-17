#![expect(
    unused_crate_dependencies,
    reason = "the binary links every dependency of the package and uses only some"
)]

mod cli;

use anyhow::{Context, Result};
use carl::{
    app::{App, WorkerCommand, WorkerUpdate, spawn_worker},
    backend::{BackendState, CalendarBackend, EventKitBackend, MockBackend, OfflineBackend},
    cache::Cache,
    channel::SendOrDrop as _,
    config::Config,
    terminal_input::{pointer_cancel_from_focus_loss, pointer_event_from_crossterm},
    ui,
};
use crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture, Event, EventStream},
    execute,
    terminal::{
        Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode,
        enable_raw_mode,
    },
};
use futures_util::StreamExt;
use ratatui::{Terminal, backend::CrosstermBackend, layout::Rect};
use std::{
    io::{self, Stdout},
    path::PathBuf,
    sync::Arc,
};
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> Result<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        cli::print_help();
        return Ok(());
    }
    if args.iter().any(|arg| arg == "--version" || arg == "-V") {
        cli::print_version();
        return Ok(());
    }
    if args.as_slice() == ["config", "path"] {
        cli::print_config_path();
        return Ok(());
    }

    let config = Config::load().context("loading configuration")?;
    ui::install_palette(ui::Palette::from_config(&config.colors));
    let data_dir =
        std::env::var_os("CARL_DATA_DIR").map_or_else(Config::data_directory, PathBuf::from);
    let (cache, cache_recovery) = Cache::open_with_recovery(data_dir.join("cache.sqlite3"))
        .context("opening local calendar cache")?;
    if cache_recovery.is_some() {
        cli::print_cache_recovery_notice();
    }
    if args.first().is_some_and(|arg| arg == "cache") {
        return cli::run_cache_command(args.get(1).map(String::as_str), &cache, &config);
    }
    let use_mock =
        args.iter().any(|arg| arg == "--mock") || config.backend.eq_ignore_ascii_case("mock");
    if args.first().is_some_and(|arg| arg == "debug-events") {
        return cli::run_debug_events(&args, &config, &cache, use_mock).await;
    }
    if args.first().is_some_and(|arg| arg == "doctor") {
        return cli::run_doctor(&config, &cache, use_mock).await;
    }
    run_tui(config, cache, cache_recovery.is_some(), use_mock).await
}

/// Starts the interactive calendar after every subcommand had its chance.
async fn run_tui(
    config: Config,
    cache: Cache,
    cache_recovered: bool,
    use_mock: bool,
) -> Result<()> {
    config
        .write_example_if_missing()
        .context("creating default configuration")?;
    let snapshot = cache.load_snapshot().context("loading cached calendars")?;

    let (backend, startup_error) = connect_backend(&config, use_mock).await;
    let refresh_seconds = config.refresh_seconds;
    let cache_past_days = config.cache.past_days;
    let cache_future_days = config.cache.future_days;
    let mut app = App::new(config, snapshot);
    if cache_recovered {
        app.apply_update(WorkerUpdate::Error(
            "Cache was corrupted and has been quarantined. Calendar data will be reloaded from EventKit."
                .into(),
        ));
    }
    if let Some(error) = startup_error {
        app.apply_update(WorkerUpdate::Error(error));
        app.apply_update(WorkerUpdate::BackendState(BackendState::Disconnected));
    } else {
        app.apply_update(WorkerUpdate::BackendState(BackendState::Connected));
    }
    let (commands, updates) = spawn_worker(
        backend,
        cache,
        refresh_seconds,
        cache_past_days,
        cache_future_days,
    );
    let mut terminal = TerminalSession::enter()?;
    event_loop(&mut app, &mut terminal, &commands, updates).await
}

/// Falls back to the offline cache, so the TUI starts even without `EventKit`.
async fn connect_backend(
    config: &Config,
    use_mock: bool,
) -> (Arc<dyn CalendarBackend>, Option<String>) {
    if use_mock {
        return (Arc::new(MockBackend::seeded()), None);
    }
    match EventKitBackend::connect(config.service_path.as_deref()).await {
        Ok(backend) => (Arc::new(backend), None),
        Err(error) => {
            let message = format!("{error}; showing offline cache");
            (
                Arc::new(OfflineBackend::new(error.to_string())),
                Some(message),
            )
        }
    }
}

/// Owns the redraw cycle until the user quits or the input stream ends.
async fn event_loop(
    app: &mut App,
    terminal: &mut TerminalSession,
    commands: &mpsc::UnboundedSender<WorkerCommand>,
    mut updates: mpsc::UnboundedReceiver<WorkerUpdate>,
) -> Result<()> {
    let mut events = EventStream::new();
    // Input and backend updates wake the loop immediately. The low-frequency tick
    // only advances relative-time labels and expires transient status messages.
    let mut redraw = tokio::time::interval(std::time::Duration::from_secs(1));

    loop {
        let size = terminal.terminal.size()?;
        ui::sync_timeline_viewport(app, Rect::new(0, 0, size.width, size.height));
        terminal.terminal.draw(|frame| ui::draw(frame, app))?;
        let calendar_geometry =
            ui::calendar_hit_geometry(app, Rect::new(0, 0, size.width, size.height));
        tokio::select! {
            maybe_event = events.next() => match maybe_event {
                Some(Ok(Event::Key(key))) => {
                    if let Some(command) = app.handle_key(key) {
                        let command = app.begin_mutation_session(command);
                        app.note_dispatched_mutation(&command);
                        commands.send_or_drop(command);
                    }
                }
                Some(Ok(Event::Mouse(mouse))) => {
                    if let Some(action) = app.handle_pointer_with_hit_test(
                        pointer_event_from_crossterm(mouse),
                        calendar_geometry.as_ref(),
                    ) {
                        // Pointer drag is only another source of the existing
                        // action workflow. No event state is changed until the
                        // worker confirms the normal update request.
                        app.cancel_drag_session();
                        if let Some(command) = app.execute_action(action) {
                            let command = app.begin_mutation_session(command);
                            app.note_dispatched_mutation(&command);
                            commands.send_or_drop(command);
                        }
                    }
                }
                Some(Ok(Event::FocusLost)) => {
                    app.handle_pointer(pointer_cancel_from_focus_loss());
                }
                Some(Ok(Event::Resize(_, _))) => terminal.terminal.autoresize()?,
                Some(Ok(_)) => {}
                Some(Err(error)) => return Err(error.into()),
                None => break,
            },
            Some(update) = updates.recv() => {
                let recovered = matches!(
                    update,
                    WorkerUpdate::BackendState(BackendState::Connected)
                ) && !matches!(app.backend_state, BackendState::Connected);
                app.apply_update(update);
                if recovered {
                    commands.send_or_drop(WorkerCommand::RefreshRange(
                        app.visible_range_request(),
                    ));
                }
            },
            _ = redraw.tick() => {},
        }
        if app.should_quit {
            break;
        }
    }
    Ok(())
}

struct TerminalSession {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalSession {
    fn enter() -> Result<Self> {
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        // Clear through crossterm: ratatui's `Terminal::clear` asks the terminal for the cursor
        // position, and a pseudo-terminal without a reader never answers.
        if let Err(error) = execute!(
            stdout,
            EnterAlternateScreen,
            Clear(ClearType::All),
            EnableMouseCapture
        ) {
            abandon_entry(&mut stdout);
            return Err(error.into());
        }
        let terminal = Terminal::new(CrosstermBackend::new(stdout))?;
        Ok(Self { terminal })
    }
}

/// Restores a partially-entered terminal, because no `TerminalSession` exists yet to do it.
#[expect(
    clippy::let_underscore_must_use,
    reason = "the caller reports the entry error; each restore step runs even when one fails"
)]
fn abandon_entry(stdout: &mut Stdout) {
    let _ = execute!(stdout, LeaveAlternateScreen, DisableMouseCapture);
    let _ = disable_raw_mode();
}

impl Drop for TerminalSession {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "Drop cannot return an error, and each restore step runs even when one fails"
    )]
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            self.terminal.backend_mut(),
            LeaveAlternateScreen,
            DisableMouseCapture
        );
        let _ = self.terminal.show_cursor();
    }
}
