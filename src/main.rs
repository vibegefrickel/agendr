//! The `agendr` binary: the command line, the backend connection and the terminal loop.

mod cli;
mod event_loop;

use agendr::{
    app::{App, WorkerUpdate, spawn_worker},
    backend::{
        BackendError, BackendState, CalendarBackend, EventKitBackend, MockBackend, OfflineBackend,
    },
    cache::{Cache, CacheRecovery},
    config::Config,
    folders::Folders,
    model::Snapshot,
};
use anyhow::{Context, Result};
use clap::Parser as _;
use cli::{Cli, Command, ConfigAction};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::{
    io::{self, IsTerminal as _},
    process::ExitCode,
    sync::Arc,
    time::Duration,
};
use tokio::task::JoinHandle;
use tuilibr::terminal::{Modes, Session, install_panic_hook_with};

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

    let folders = Folders::from_env();
    let config = Config::load().context("loading configuration")?;
    // The TUI owns the screen, so only a command logs to a terminal stderr.
    let is_command = arguments.is_logging_command();
    let log_problem = cli::init_logging(&folders.log, is_command && io::stderr().is_terminal());
    if is_command && let Some(problem) = &log_problem {
        cli::print_notice(problem).context("writing the log file notice")?;
    }
    let use_mock = arguments.mock;
    // A demo run never touches the real cache, because a mock sync replaces the cached calendars.
    let cache_name = if use_mock {
        "mock-cache.sqlite3"
    } else {
        "cache.sqlite3"
    };
    let ((cache, snapshot), cache_recovery) =
        Cache::open_with_snapshot(folders.cache.join(cache_name))
            .context("opening local calendar cache")?;
    if let Some(recovery) = &cache_recovery {
        cli::print_notice(&cli::cache_recovery_notice(&recovery.quarantined_paths))
            .context("writing the cache recovery notice")?;
    }
    match &arguments.command {
        Some(Command::Cache { action }) => {
            cli::end_on_closed_pipe(cli::run_cache_command(*action, &cache, &config))
        }
        Some(Command::DebugEvents(options)) => {
            cli::end_on_closed_pipe(cli::run_debug_events(options, &config, &cache, use_mock).await)
        }
        Some(Command::Doctor) => {
            let mut out = cli::CommandOutput::unlocked();
            cli::end_on_closed_pipe(cli::run_doctor(&config, &cache, use_mock, &mut out).await)
        }
        // `config path` returned above, so this arm starts the TUI.
        Some(Command::Config { .. }) | None => {
            let notices = StartupNotices {
                log_problem,
                cache_recovery,
            };
            run_tui(config, (cache, snapshot), notices, use_mock).await
        }
    }
}

/// The startup problems that the TUI shows in the status line, because it hides stderr.
struct StartupNotices {
    log_problem: Option<String>,
    cache_recovery: Option<CacheRecovery>,
}

/// Starts the interactive calendar.
async fn run_tui(
    config: Config,
    (cache, snapshot): (Cache, Snapshot),
    notices: StartupNotices,
    use_mock: bool,
) -> Result<()> {
    config
        .write_example_if_missing()
        .context("creating default configuration")?;

    let (backend, startup_error) = connect_backend(&config, use_mock).await;
    let refresh_seconds = config.refresh_seconds;
    let cache_past_days = config.cache.past_days;
    let cache_future_days = config.cache.future_days;
    let mut app = App::new(config, snapshot);
    apply_startup_state(&mut app, notices, startup_error);
    let (commands, updates, worker) = spawn_worker(
        backend,
        cache,
        app.clock.clone(),
        refresh_seconds,
        cache_past_days,
        cache_future_days,
    );
    let modes = Modes {
        mouse: true,
        ..Modes::default()
    };
    // A panic in the TUI must not leave the terminal in raw mode, so the hook restores it first.
    // A panic on another thread goes to the log, because stderr damages the screen.
    install_panic_hook_with(modes, |info| {
        tracing::error!("panic on a worker thread: {info}");
    });
    let mut session = Session::enter(modes)?;
    let mut terminal = Terminal::new(CrosstermBackend::new(io::stdout()))?;
    let result = event_loop::run(&mut app, &mut terminal, &mut session, &commands, updates).await;
    // The loop error comes first, because a lost terminal also fails the restore.
    let restored = session.restore();
    // The user sees the shell at once. The worker then runs the changes that still wait.
    drop(commands);
    finish_worker(worker).await;
    result?;
    Ok(restored?)
}

/// The time that the worker gets for the waiting changes after a quit. Then the runtime drops
/// it, and the helper gets SIGKILL.
const WORKER_EXIT_LIMIT: Duration = Duration::from_secs(5);

/// Waits until the worker ran each waiting command and ended the backend.
async fn finish_worker(worker: JoinHandle<()>) {
    match tokio::time::timeout(WORKER_EXIT_LIMIT, worker).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::error!("the worker ended with an error: {error}"),
        Err(_) => tracing::warn!("the worker did not end within {WORKER_EXIT_LIMIT:?} after quit"),
    }
}

/// Shows the startup problems in the status line, because the TUI hides stderr.
///
/// The status line shows one text, so the backend error comes last.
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

#[cfg(test)]
mod tests {
    use super::{
        App, BackendError, BackendState, StartupNotices, WorkerUpdate, apply_startup_state, cli,
        offline_fallback,
    };
    use agendr::{app::StatusKind, cache::CacheRecovery, config::Config, model::Snapshot};
    use std::path::PathBuf;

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
