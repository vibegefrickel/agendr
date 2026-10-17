//! Command-line subcommands, their plain-text output and the log setup.

mod debug_events;
mod doctor;
mod output;

pub(crate) use debug_events::run_from_args as run_debug_events;
pub(crate) use doctor::run_doctor;
pub(crate) use output::end_on_closed_pipe;

use crate::log_file::{CappedLog, LOG_CAP};
use anyhow::Result;
use carl::{cache::Cache, config::Config};
use output::CommandOutput;
use std::{
    io::{self, Write},
    path::Path,
    sync::Arc,
};
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt as _, util::SubscriberInitExt as _};

/// The notice for a quarantined cache. The stderr line and the TUI status show this text.
pub(crate) const CACHE_RECOVERY_NOTICE: &str = "carl found a corrupt cache and moved it to \
     quarantine. carl reloads the calendar data from EventKit.";

/// The environment variable with the log filter, in the `EnvFilter` directive syntax.
const LOG_FILTER_VARIABLE: &str = "CARL_LOG";

/// The filter without `CARL_LOG`. No event at this level contains an event title.
const DEFAULT_LOG_FILTER: &str = "warn";

/// The name of the log file in the data directory.
const LOG_FILE_NAME: &str = "carl.log";

/// Answers `--help` without loading configuration or the cache.
pub(crate) fn print_help() -> Result<()> {
    writeln!(
        CommandOutput::locked(),
        "carl {}\n\nUSAGE:\n    carl [--mock]\n    carl doctor [--mock]\n    carl debug-events YYYY-MM-DD [--refresh] [--range-start YYYY-MM-DD --range-end YYYY-MM-DD] [--mock]\n    carl cache <info|vacuum|prune>\n    carl config path\n\nOPTIONS:\n    --mock         Use demo calendars without EventKit\n    doctor         Check configuration, cache, and EventKit connectivity\n    debug-events   Event-pipeline diagnostic for one local calendar day\n    --refresh      Authoritatively refresh the diagnostic/provider range\n    --range-start  Inclusive local provider diagnostic range start\n    --range-end    Exclusive local provider diagnostic range end\n    -h, --help     Print help\n    -V, --version  Print version",
        env!("CARGO_PKG_VERSION")
    )?;
    Ok(())
}

/// Answers `--version` without loading configuration or the cache.
pub(crate) fn print_version() -> Result<()> {
    writeln!(
        CommandOutput::locked(),
        "carl {}",
        env!("CARGO_PKG_VERSION")
    )?;
    Ok(())
}

/// Answers `config path` before the configuration file exists.
pub(crate) fn print_config_path() -> Result<()> {
    writeln!(CommandOutput::locked(), "{}", Config::path().display())?;
    Ok(())
}

/// Tells the user on stderr about a startup problem: the cache recovery or the log file.
pub(crate) fn print_notice(notice: &str) -> io::Result<()> {
    write_notice(&mut io::stderr(), notice)
}

/// A closed stderr loses only the notice, and the TUI status line shows it too. Thus carl
/// ignores that error. Each other write error goes to the caller.
fn write_notice(stderr: &mut impl Write, notice: &str) -> io::Result<()> {
    match writeln!(stderr, "{notice}") {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

/// Sends diagnostics to `carl.log`, because the TUI owns the screen. When `stderr` is true, a
/// command also logs to stderr. The log is optional, so a problem does not stop carl: the
/// function gives the problem back for the status line or stderr.
pub(crate) fn init_logging(data_directory: &Path, stderr: bool) -> Option<String> {
    let (filter, invalid) = log_filter(std::env::var(LOG_FILTER_VARIABLE).ok().as_deref());
    let (file_layer, problem) = match open_log(data_directory) {
        Ok(file) => (
            Some(fmt::layer().with_ansi(false).with_writer(Arc::new(file))),
            None,
        ),
        Err(error) => (
            None,
            Some(format!("carl cannot write the log file: {error}")),
        ),
    };
    let started = tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(stderr.then(|| fmt::layer().with_writer(io::stderr)))
        .try_init();
    if let Err(error) = started {
        return Some(format!("carl cannot start the log: {error}"));
    }
    if let Some(error) = invalid {
        tracing::warn!(%error, "CARL_LOG is invalid, carl logs warnings and errors only");
    }
    problem
}

/// Creates the data directory first, because the log opens before the cache.
fn open_log(data_directory: &Path) -> io::Result<CappedLog> {
    std::fs::create_dir_all(data_directory)?;
    CappedLog::open(data_directory.join(LOG_FILE_NAME), LOG_CAP)
}

/// Parses the `CARL_LOG` value. An empty or invalid value gives the default filter, and an
/// invalid value also gives its parse error for the log.
fn log_filter(directives: Option<&str>) -> (EnvFilter, Option<String>) {
    let Some(directives) = directives.filter(|directives| !directives.trim().is_empty()) else {
        return (EnvFilter::new(DEFAULT_LOG_FILTER), None);
    };
    match EnvFilter::try_new(directives) {
        Ok(filter) => (filter, None),
        Err(error) => (EnvFilter::new(DEFAULT_LOG_FILTER), Some(error.to_string())),
    }
}

pub(crate) fn run_cache_command(
    command: Option<&str>,
    cache: &Cache,
    config: &Config,
) -> Result<()> {
    let mut out = CommandOutput::locked();
    match command {
        Some("info") => {
            let stats = cache.stats()?;
            writeln!(
                out,
                "Carl Cache\n\nPath                  {}\nSize                  {} bytes\nEvents                {}\nCalendars             {}\nFetched ranges        {}\nOldest cached event   {}\nNewest cached event   {}\nSchema version        {}\nRetention window      -{} / +{} days\nIntegrity             OK",
                cache.path().display(),
                stats.bytes,
                stats.event_count,
                stats.calendar_count,
                stats.fetched_range_count,
                stats.oldest_event.as_deref().unwrap_or("none"),
                stats.newest_event.as_deref().unwrap_or("none"),
                stats.schema_version,
                config.cache.past_days,
                config.cache.future_days,
            )?;
            Ok(())
        }
        Some("vacuum") => {
            cache.vacuum()?;
            writeln!(out, "Vacuumed {}", cache.path().display())?;
            Ok(())
        }
        Some("prune") => {
            let before = cache.stats()?.bytes;
            let now = chrono::Utc::now();
            let removed = cache.prune_outside(
                now - chrono::Duration::days(i64::from(config.cache.past_days)),
                now + chrono::Duration::days(i64::from(config.cache.future_days)),
            )?;
            let after = cache.stats()?.bytes;
            writeln!(
                out,
                "Pruned {removed} cached events ({before} → {after} bytes)"
            )?;
            Ok(())
        }
        _ => anyhow::bail!("usage: carl cache <info|vacuum|prune>"),
    }
}

#[cfg(test)]
mod tests {
    use super::{CACHE_RECOVERY_NOTICE, log_filter, write_notice};
    use std::io::{self, Write};
    use tracing_subscriber::filter::LevelFilter;

    /// A writer whose each write fails with the same error kind.
    struct FailingWriter(io::ErrorKind);

    impl Write for FailingWriter {
        fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
            Err(self.0.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(self.0.into())
        }
    }

    #[test]
    fn without_carl_log_carl_logs_warnings_and_errors_only() {
        for value in [None, Some(""), Some("  ")] {
            let (filter, invalid) = log_filter(value);
            assert_eq!(
                filter.max_level_hint(),
                Some(LevelFilter::WARN),
                "{value:?}"
            );
            assert_eq!(invalid, None);
        }
    }

    #[test]
    fn carl_log_sets_the_level_and_the_targets() {
        let (filter, _) = log_filter(Some("debug"));
        assert_eq!(filter.max_level_hint(), Some(LevelFilter::DEBUG));
        let (filter, _) = log_filter(Some("carl::range=trace"));
        assert_eq!(filter.max_level_hint(), Some(LevelFilter::TRACE));
    }

    #[test]
    fn an_invalid_carl_log_falls_back_to_the_default_and_names_the_error() {
        let (filter, invalid) = log_filter(Some("carl=loud"));
        assert_eq!(filter.max_level_hint(), Some(LevelFilter::WARN));
        assert!(invalid.is_some());
    }

    #[test]
    fn a_notice_ignores_only_a_closed_stderr() {
        let notice = CACHE_RECOVERY_NOTICE;
        assert!(write_notice(&mut FailingWriter(io::ErrorKind::BrokenPipe), notice).is_ok());
        assert!(write_notice(&mut FailingWriter(io::ErrorKind::PermissionDenied), notice).is_err());
        let mut stderr = Vec::new();
        write_notice(&mut stderr, notice).unwrap();
        assert_eq!(stderr, format!("{CACHE_RECOVERY_NOTICE}\n").into_bytes());
    }

    #[test]
    fn the_cache_recovery_notice_uses_no_perfect_or_future_tense() {
        for phrase in ["has been", "will be", "was corrupted"] {
            assert!(!CACHE_RECOVERY_NOTICE.contains(phrase), "{phrase}");
        }
        assert!(CACHE_RECOVERY_NOTICE.contains("quarantine"));
    }
}
