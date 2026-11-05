#![expect(
    unused_crate_dependencies,
    reason = "the binary links every dependency of the package and uses only some"
)]

mod cli;
mod log_file;

use agendr::{
    app::{App, WorkerCommand, WorkerUpdate, spawn_worker},
    backend::{
        BackendError, BackendState, CalendarBackend, EventKitBackend, MockBackend, OfflineBackend,
    },
    cache::{Cache, CacheRecovery},
    channel::SendOrDrop as _,
    config::Config,
    terminal_input::{pointer_cancel_from_focus_loss, pointer_event_from_crossterm},
    ui,
};
use anyhow::{Context, Result};
use clap::Parser as _;
use cli::{Cli, Command, ConfigAction};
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
    io::{self, IsTerminal as _, Stdout, Write},
    path::PathBuf,
    process::ExitCode,
    sync::Arc,
};
use tokio::sync::mpsc;

#[tokio::main]
async fn main() -> Result<ExitCode> {
    match Cli::try_parse() {
        Ok(arguments) => run(arguments).await.map(|()| ExitCode::SUCCESS),
        Err(error) => cli::finish_parse(&error),
    }
}

/// Runs the parsed command. Without a command, agendr starts the TUI.
async fn run(arguments: Cli) -> Result<()> {
    // `config path` answers before the configuration file exists.
    if matches!(
        arguments.command,
        Some(Command::Config {
            action: ConfigAction::Path
        })
    ) {
        return cli::end_on_closed_pipe(cli::print_config_path());
    }

    let config = Config::load().context("loading configuration")?;
    let data_directory =
        std::env::var_os("AGENDR_DATA_DIR").map_or_else(Config::data_directory, PathBuf::from);
    // The TUI owns the screen, so only a command logs to a terminal stderr.
    let is_command = arguments.is_logging_command();
    let log_problem = cli::init_logging(&data_directory, is_command && io::stderr().is_terminal());
    if is_command && let Some(problem) = &log_problem {
        cli::print_notice(problem).context("writing the log file notice")?;
    }
    let (cache, cache_recovery) = Cache::open_with_recovery(data_directory.join("cache.sqlite3"))
        .context("opening local calendar cache")?;
    if let Some(recovery) = &cache_recovery {
        cli::print_notice(&cli::cache_recovery_notice(&recovery.quarantined_paths))
            .context("writing the cache recovery notice")?;
    }
    let use_mock = arguments.use_mock() || config.backend.eq_ignore_ascii_case("mock");
    match &arguments.command {
        Some(Command::Cache { action }) => {
            cli::end_on_closed_pipe(cli::run_cache_command(*action, &cache, &config))
        }
        Some(Command::DebugEvents(options)) => {
            cli::end_on_closed_pipe(cli::run_debug_events(options, &config, &cache, use_mock).await)
        }
        Some(Command::Doctor { .. }) => {
            let mut out = cli::CommandOutput::unlocked();
            cli::end_on_closed_pipe(cli::run_doctor(&config, &cache, use_mock, &mut out).await)
        }
        // `config path` returned above.
        Some(Command::Config { .. }) | None => {
            let notices = StartupNotices {
                log_problem,
                cache_recovery,
            };
            run_tui(config, cache, notices, use_mock).await
        }
    }
}

/// The startup problems that the TUI shows in the status line, because it hides stderr.
struct StartupNotices {
    log_problem: Option<String>,
    cache_recovery: Option<CacheRecovery>,
}

/// Starts the interactive calendar. It runs only when no subcommand handled the call.
async fn run_tui(
    config: Config,
    cache: Cache,
    notices: StartupNotices,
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
    apply_startup_state(&mut app, notices, startup_error);
    let (commands, updates) = spawn_worker(
        backend,
        cache,
        app.clock,
        refresh_seconds,
        cache_past_days,
        cache_future_days,
    );
    let mut terminal = TerminalSession::enter()?;
    event_loop(&mut app, &mut terminal, &commands, updates).await
}

/// Shows the startup problems in the status line, because the TUI hides stderr. The status line
/// shows one text, so the backend error comes last.
fn apply_startup_state(app: &mut App, notices: StartupNotices, startup_error: Option<String>) {
    if let Some(problem) = notices.log_problem {
        app.apply_update(WorkerUpdate::Error(problem));
    }
    if let Some(recovery) = notices.cache_recovery {
        app.apply_update(WorkerUpdate::Error(cli::cache_recovery_notice(
            &recovery.quarantined_paths,
        )));
    }
    if let Some(error) = startup_error {
        app.apply_update(WorkerUpdate::Error(error));
        app.apply_update(WorkerUpdate::BackendState(BackendState::Disconnected));
    } else {
        app.apply_update(WorkerUpdate::BackendState(BackendState::Connected));
    }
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
        Err(error) => offline_fallback(&error),
    }
}

/// Builds the offline backend and the startup text, so that a test needs no helper process.
fn offline_fallback(error: &BackendError) -> (Arc<dyn CalendarBackend>, Option<String>) {
    let message = format!("{error}; showing offline cache");
    (
        Arc::new(OfflineBackend::new(error.to_string())),
        Some(message),
    )
}

/// Owns the redraw cycle until the user quits or the input stream ends.
async fn event_loop(
    app: &mut App,
    terminal: &mut TerminalSession,
    commands: &mpsc::UnboundedSender<WorkerCommand>,
    mut updates: mpsc::UnboundedReceiver<WorkerUpdate>,
) -> Result<()> {
    let mut events = EventStream::new();
    // Input and worker updates wake the loop at once. The tick of 1 s only moves the
    // relative-time labels forward and expires the status messages.
    let mut redraw = tokio::time::interval(std::time::Duration::from_secs(1));

    loop {
        let size = terminal.terminal.size()?;
        let area = Rect::new(0, 0, size.width, size.height);
        // A resize can zoom in to a level that fits, and that level shows another range.
        if let Some(command) = ui::sync_timeline_viewport(app, area) {
            commands.send_or_drop(app.dispatch(command));
        }
        terminal.terminal.draw(|frame| ui::draw(frame, app))?;
        let calendar_geometry = ui::calendar_hit_geometry(app, area);
        tokio::select! {
            maybe_event = events.next() => {
                let command = match maybe_event {
                    Some(Ok(Event::Key(key))) => app.handle_key(key),
                    Some(Ok(Event::Mouse(mouse))) => {
                        let range_before = app.view_range();
                        let action = app.handle_pointer_with_hit_test(
                            pointer_event_from_crossterm(mouse),
                            calendar_geometry.as_ref(),
                        );
                        // A drag gives a normal action. The event changes only when the
                        // worker confirms the update request.
                        let command = action.and_then(|action| {
                            app.cancel_drag_session();
                            app.execute_action(action)
                        });
                        // A click on a Month padding cell can move the grid to another month.
                        command.or_else(|| app.range_request_after_change(range_before))
                    }
                    Some(Ok(Event::FocusLost)) => {
                        app.handle_pointer(pointer_cancel_from_focus_loss());
                        None
                    }
                    // A resize needs no arm. The loop runs again, and `draw` resizes the
                    // buffers to the new terminal size.
                    Some(Ok(_)) => None,
                    Some(Err(error)) => return Err(error.into()),
                    None => break,
                };
                // The key path and the pointer path leave the UI through one dispatch.
                if let Some(command) = command {
                    commands.send_or_drop(app.dispatch(command));
                }
            }
            Some(update) = updates.recv() => {
                let recovered = matches!(
                    update,
                    WorkerUpdate::BackendState(BackendState::Connected)
                ) && !matches!(app.backend.state, BackendState::Connected);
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

/// The alternate screen in raw mode. Its drop restores the terminal, also after an error.
struct TerminalSession {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalSession {
    fn enter() -> Result<Self> {
        enable_raw_mode()?;
        let terminal = enter_screen(
            &mut io::stdout(),
            || Terminal::new(CrosstermBackend::new(io::stdout())),
            disable_raw_mode,
        )?;
        Ok(Self { terminal })
    }
}

/// Runs the entry steps after raw mode and restores the terminal when one of them fails.
///
/// The caller gives the raw mode step, so that a test can observe it without a real terminal.
fn enter_screen<W: Write, T>(
    writer: &mut W,
    create_terminal: impl FnOnce() -> io::Result<T>,
    leave_raw_mode: impl FnOnce() -> io::Result<()>,
) -> io::Result<T> {
    // Clear through crossterm. The `Terminal::clear` of ratatui asks the terminal for the cursor
    // position, and a pseudo-terminal without a reader never answers.
    let entered = execute!(
        writer,
        EnterAlternateScreen,
        Clear(ClearType::All),
        EnableMouseCapture
    )
    .and_then(|()| create_terminal());
    if entered.is_err() {
        abandon_entry(writer, leave_raw_mode);
    }
    entered
}

/// Restores a partly entered terminal, because no `TerminalSession` exists yet to do it.
#[expect(
    clippy::let_underscore_must_use,
    reason = "the caller reports the entry error, and each restore step runs even when one fails"
)]
fn abandon_entry(writer: &mut impl Write, leave_raw_mode: impl FnOnce() -> io::Result<()>) {
    let _ = execute!(writer, LeaveAlternateScreen, DisableMouseCapture);
    let _ = leave_raw_mode();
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

#[cfg(test)]
mod tests {
    use super::{
        App, BackendError, BackendState, StartupNotices, WorkerUpdate, apply_startup_state, cli,
        enter_screen, offline_fallback,
    };
    use agendr::{app::StatusKind, cache::CacheRecovery, config::Config, model::Snapshot};
    use crossterm::{event::DisableMouseCapture, execute, terminal::LeaveAlternateScreen};
    use std::{cell::Cell, io, path::PathBuf};

    /// The escape sequences that leave the alternate screen and stop mouse capture.
    fn restore_sequence() -> Vec<u8> {
        let mut sequence = Vec::new();
        execute!(sequence, LeaveAlternateScreen, DisableMouseCapture).unwrap();
        sequence
    }

    #[test]
    fn a_failed_terminal_creation_restores_the_screen_the_mouse_and_raw_mode() {
        let mut screen = Vec::new();
        let raw_mode_left = Cell::new(false);

        let result = enter_screen(
            &mut screen,
            || Err::<(), _>(io::Error::other("no terminal size")),
            || {
                raw_mode_left.set(true);
                Ok(())
            },
        );

        assert!(result.is_err());
        assert!(screen.ends_with(&restore_sequence()));
        assert!(raw_mode_left.get());
    }

    #[test]
    fn a_successful_entry_keeps_the_alternate_screen_and_raw_mode() {
        let mut screen = Vec::new();
        let raw_mode_left = Cell::new(false);

        enter_screen(
            &mut screen,
            || Ok(()),
            || {
                raw_mode_left.set(true);
                Ok(())
            },
        )
        .unwrap();

        assert!(!screen.ends_with(&restore_sequence()));
        assert!(!raw_mode_left.get());
    }

    #[test]
    fn the_tui_shows_the_same_cache_recovery_notice_as_stderr() {
        let mut app = App::new(Config::default(), Snapshot::default());

        let notices = StartupNotices {
            log_problem: Some("agendr cannot write the log file".into()),
            cache_recovery: Some(CacheRecovery {
                quarantined_paths: vec![PathBuf::from("/tmp/cache.sqlite3.corrupt-1")],
            }),
        };
        apply_startup_state(&mut app, notices, None);

        let status = app.status().unwrap();
        assert_eq!(
            status.text,
            cli::cache_recovery_notice(&[PathBuf::from("/tmp/cache.sqlite3.corrupt-1")])
        );
        assert!(status.text.contains("/tmp/cache.sqlite3.corrupt-1"));
        assert_eq!(status.kind, StatusKind::Error);
    }

    #[test]
    fn the_tui_shows_a_log_file_problem_in_the_status_line() {
        let mut app = App::new(Config::default(), Snapshot::default());
        let notices = StartupNotices {
            log_problem: Some("agendr cannot write the log file: denied".into()),
            cache_recovery: None,
        };

        apply_startup_state(&mut app, notices, None);

        let status = app.status().unwrap();
        assert_eq!(status.text, "agendr cannot write the log file: denied");
        assert_eq!(status.kind, StatusKind::Error);
    }

    #[test]
    fn a_startup_error_shows_in_the_status_line_and_disconnects_the_backend() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.apply_update(WorkerUpdate::BackendState(BackendState::Connected));

        apply_startup_state(
            &mut app,
            StartupNotices {
                log_problem: Some("agendr cannot write the log file".into()),
                cache_recovery: None,
            },
            Some("helper missing; showing offline cache".into()),
        );

        // The backend error comes last, so that it stays in the status line.
        let status = app.status().unwrap();
        assert_eq!(status.text, "helper missing; showing offline cache");
        assert_eq!(status.kind, StatusKind::Error);
        assert_eq!(app.backend.state, BackendState::Disconnected);
    }

    #[test]
    fn a_start_without_a_startup_error_connects_the_backend() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.apply_update(WorkerUpdate::BackendState(BackendState::Disconnected));

        let notices = StartupNotices {
            log_problem: None,
            cache_recovery: None,
        };
        apply_startup_state(&mut app, notices, None);

        assert_eq!(app.backend.state, BackendState::Connected);
    }

    #[tokio::test]
    async fn a_failed_connection_falls_back_to_the_offline_cache() {
        let error = BackendError::Unavailable("helper missing".into());

        let (backend, message) = offline_fallback(&error);

        assert_eq!(
            message.as_deref(),
            Some(format!("{error}; showing offline cache").as_str())
        );
        let Err(offline) = backend.authorization_status().await else {
            panic!("the offline backend answered");
        };
        assert!(offline.to_string().contains(&error.to_string()));
    }
}
