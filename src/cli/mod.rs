//! Command-line subcommands, their plain-text output and the log setup.

mod args;
mod debug_events;
mod doctor;
mod output;

pub(crate) use args::{CacheAction, Cli, Command, ConfigAction, DebugEventsArgs};
pub(crate) use debug_events::run as run_debug_events;
pub(crate) use doctor::run_doctor;
pub(crate) use output::{CommandOutput, end_on_closed_pipe};

use crate::log_file::{CappedLog, LOG_CAP};
use agendr::{cache::Cache, config::Config};
use anyhow::Result;
use jiff::{SignedDuration, Timestamp};
use std::{
    io::{self, Write},
    path::Path,
    process::ExitCode,
    sync::Arc,
};
use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt as _, util::SubscriberInitExt as _};

/// Writes the help, the version or the usage error of clap. A usage error ends agendr with exit
/// code 1. A closed stdout ends `--help` without an error.
pub(crate) fn finish_parse(error: &clap::Error) -> Result<ExitCode> {
    match error.print() {
        Err(problem) if problem.kind() != io::ErrorKind::BrokenPipe => return Err(problem.into()),
        _ => {}
    }
    Ok(if error.use_stderr() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

/// The notice for a quarantined cache on stderr and in the TUI status. It names the quarantined
/// files, so that the user can find them.
pub(crate) fn cache_recovery_notice(quarantined_paths: &[std::path::PathBuf]) -> String {
    let mut notice = String::from("agendr found a corrupt cache and moved it to quarantine");
    if !quarantined_paths.is_empty() {
        let paths = quarantined_paths
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        notice.push_str(": ");
        notice.push_str(&paths);
    }
    notice.push_str(". agendr reloads the calendar data from EventKit.");
    notice
}

/// The environment variable with the log filter, in the `EnvFilter` directive syntax.
const LOG_FILTER_VARIABLE: &str = "AGENDR_LOG";

/// The filter without `AGENDR_LOG`. No event at this level contains an event title.
const DEFAULT_LOG_FILTER: &str = "warn";

/// The name of the log file in the data directory.
const LOG_FILE_NAME: &str = "agendr.log";

/// Answers `config path` before the configuration file exists.
pub(crate) fn print_config_path() -> Result<()> {
    writeln!(CommandOutput::locked(), "{}", Config::path().display())?;
    Ok(())
}

/// Tells the user on stderr about a startup problem: the cache recovery or the log file.
pub(crate) fn print_notice(notice: &str) -> io::Result<()> {
    write_notice(&mut io::stderr(), notice)
}

/// A closed stderr loses only the notice, and the TUI status line shows it too. Thus agendr
/// ignores that error. Each other write error goes to the caller.
fn write_notice(stderr: &mut impl Write, notice: &str) -> io::Result<()> {
    match writeln!(stderr, "{notice}") {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
        result => result,
    }
}

/// Sends diagnostics to `agendr.log`, because the TUI owns the screen. If `stderr` is true, a
/// command also logs to stderr. A log problem does not stop agendr. The return value carries the
/// problem to the status line or stderr.
pub(crate) fn init_logging(data_directory: &Path, stderr: bool) -> Option<String> {
    let (filter, invalid) = log_filter(std::env::var(LOG_FILTER_VARIABLE).ok().as_deref());
    let (file_layer, problem) = match open_log(data_directory) {
        Ok(file) => (
            Some(fmt::layer().with_ansi(false).with_writer(Arc::new(file))),
            None,
        ),
        Err(error) => (
            None,
            Some(format!("agendr cannot write the log file: {error}")),
        ),
    };
    let started = tracing_subscriber::registry()
        .with(filter)
        .with(file_layer)
        .with(stderr.then(|| fmt::layer().with_writer(io::stderr)))
        .try_init();
    if let Err(error) = started {
        return Some(format!("agendr cannot start the log: {error}"));
    }
    if let Some(error) = invalid {
        tracing::warn!(%error, "AGENDR_LOG is invalid, agendr logs warnings and errors only");
    }
    problem
}

/// Creates the data directory first, because the log opens before the cache.
fn open_log(data_directory: &Path) -> io::Result<CappedLog> {
    std::fs::create_dir_all(data_directory)?;
    CappedLog::open(data_directory.join(LOG_FILE_NAME), LOG_CAP)
}

/// Parses the `AGENDR_LOG` value. An empty or invalid value gives the default filter. An invalid
/// value also gives its parse error for the log.
fn log_filter(directives: Option<&str>) -> (EnvFilter, Option<String>) {
    let Some(directives) = directives.filter(|directives| !directives.trim().is_empty()) else {
        return (EnvFilter::new(DEFAULT_LOG_FILTER), None);
    };
    match EnvFilter::try_new(directives) {
        Ok(filter) => (filter, None),
        Err(error) => (EnvFilter::new(DEFAULT_LOG_FILTER), Some(error.to_string())),
    }
}

/// Runs `agendr cache info`, `vacuum` or `prune` on the opened cache.
pub(crate) fn run_cache_command(action: CacheAction, cache: &Cache, config: &Config) -> Result<()> {
    let mut out = CommandOutput::locked();
    match action {
        CacheAction::Info => {
            let stats = cache.stats()?;
            writeln!(
                out,
                "agendr Cache\n\nPath                  {}\nSize                  {} bytes\nEvents                {}\nCalendars             {}\nFetched ranges        {}\nOldest cached event   {}\nNewest cached event   {}\nSchema version        {}\nRetention window      -{} / +{} days\nIntegrity             OK",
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
        CacheAction::Vacuum => {
            cache.vacuum()?;
            writeln!(out, "Vacuumed {}", cache.path().display())?;
            Ok(())
        }
        CacheAction::Prune => {
            let before = cache.stats()?.bytes;
            let now = Timestamp::now();
            let removed = cache.prune_outside(
                now - SignedDuration::from_hours(i64::from(config.cache.past_days) * 24),
                now + SignedDuration::from_hours(i64::from(config.cache.future_days) * 24),
            )?;
            // SQLite keeps the freed pages in the file. Only a vacuum shrinks it.
            let vacuum = if removed > 0 { cache.vacuum() } else { Ok(()) };
            let after = cache.stats()?.bytes;
            write_prune_report(&mut out, removed, before, after, vacuum)
        }
    }
}

/// Writes the result of `agendr cache prune`. The rows are gone also after a failed vacuum, so
/// that failure gives a hint and no error.
fn write_prune_report(
    out: &mut impl Write,
    removed: usize,
    before: u64,
    after: u64,
    vacuum: Result<()>,
) -> Result<()> {
    writeln!(
        out,
        "Pruned {removed} cached events ({before} → {after} bytes)"
    )?;
    if let Err(error) = vacuum {
        tracing::warn!("cache vacuum after prune failed: {error}");
        writeln!(
            out,
            "The vacuum failed, so the file keeps its size: {error}. Run `agendr cache vacuum` later."
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::output::tests::FailingWriter;
    use super::{
        Cache, cache_recovery_notice, init_logging, log_filter, write_notice, write_prune_report,
    };
    use std::io;
    use tracing_subscriber::filter::LevelFilter;

    #[test]
    fn a_failed_vacuum_after_a_prune_keeps_the_report_and_names_the_error() {
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.sqlite3")).unwrap();
        // A second writer holds the write lock longer than the busy timeout.
        let writer = rusqlite::Connection::open(cache.path()).unwrap();
        writer.execute_batch("BEGIN IMMEDIATE").unwrap();
        let vacuum = cache.vacuum();
        assert!(vacuum.is_err());

        let mut out = Vec::new();
        write_prune_report(&mut out, 2, 4096, 4096, vacuum).unwrap();

        assert_eq!(
            String::from_utf8(out).unwrap(),
            "Pruned 2 cached events (4096 → 4096 bytes)\nThe vacuum failed, so the file keeps its size: database is locked. Run `agendr cache vacuum` later.\n"
        );
    }

    #[test]
    fn a_failed_write_of_the_prune_report_is_an_error() {
        let mut out = FailingWriter(io::ErrorKind::PermissionDenied);
        let error = write_prune_report(&mut out, 0, 4096, 4096, Ok(())).unwrap_err();
        assert_eq!(error.to_string(), "permission denied");
    }

    /// A writer that accepts the first line and refuses each write after it.
    struct FirstLineOnly {
        lines: usize,
    }

    impl io::Write for FirstLineOnly {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            if self.lines >= 1 {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            if buf.contains(&b'\n') {
                self.lines += 1;
            }
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_failed_write_of_the_vacuum_hint_is_an_error() {
        let mut out = FirstLineOnly { lines: 0 };
        let vacuum = Err(anyhow::anyhow!("database is locked"));
        let error = write_prune_report(&mut out, 2, 4096, 4096, vacuum).unwrap_err();
        assert_eq!(error.to_string(), "permission denied");
        assert_eq!(out.lines, 1);
    }

    #[test]
    fn without_agendr_log_agendr_logs_warnings_and_errors_only() {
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
    fn agendr_log_sets_the_level_and_the_targets() {
        let (filter, _) = log_filter(Some("debug"));
        assert_eq!(filter.max_level_hint(), Some(LevelFilter::DEBUG));
        let (filter, _) = log_filter(Some("agendr::range=trace"));
        assert_eq!(filter.max_level_hint(), Some(LevelFilter::TRACE));
    }

    #[test]
    fn an_invalid_agendr_log_falls_back_to_the_default_and_names_the_error() {
        let (filter, invalid) = log_filter(Some("agendr=loud"));
        assert_eq!(filter.max_level_hint(), Some(LevelFilter::WARN));
        assert!(invalid.is_some());
    }

    #[test]
    fn a_notice_ignores_only_a_closed_stderr() {
        let notice = cache_recovery_notice(&[]);
        write_notice(&mut FailingWriter(io::ErrorKind::BrokenPipe), &notice).unwrap();
        assert!(
            write_notice(&mut FailingWriter(io::ErrorKind::PermissionDenied), &notice).is_err()
        );
        let mut stderr = Vec::new();
        write_notice(&mut stderr, &notice).unwrap();
        assert_eq!(stderr, format!("{notice}\n").into_bytes());
    }

    #[test]
    fn the_cache_recovery_notice_names_the_quarantined_files_in_simple_tenses() {
        let notice = cache_recovery_notice(&[
            std::path::PathBuf::from("/tmp/cache.sqlite3.corrupt-1"),
            std::path::PathBuf::from("/tmp/cache.sqlite3-wal.corrupt-1"),
        ]);
        for phrase in ["has been", "will be", "was corrupted"] {
            assert!(!notice.contains(phrase), "{phrase}");
        }
        assert_eq!(
            notice,
            "agendr found a corrupt cache and moved it to quarantine: /tmp/cache.sqlite3.corrupt-1, \
             /tmp/cache.sqlite3-wal.corrupt-1. agendr reloads the calendar data from EventKit."
        );
        assert!(cache_recovery_notice(&[]).starts_with("agendr found a corrupt cache"));
    }

    #[test]
    fn a_second_log_start_reports_the_problem() {
        // This is the only test of the binary that sets the global subscriber. If a test ran before
        // it in the same process, the first start also fails, so both results count.
        const PROBLEM: &str =
            "agendr cannot start the log: a global default trace dispatcher has already been set";
        let directory = tempfile::tempdir().unwrap();
        let first = init_logging(directory.path(), false);
        assert!(
            matches!(first.as_deref(), None | Some(PROBLEM)),
            "{first:?}"
        );
        assert_eq!(
            init_logging(directory.path(), false).as_deref(),
            Some(PROBLEM)
        );
        assert!(directory.path().join("agendr.log").is_file());
    }
}
