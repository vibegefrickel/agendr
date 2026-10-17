//! Command-line subcommands and their plain-text output.
#![expect(clippy::print_stderr, reason = "command-line output")]

mod debug_events;
mod doctor;
mod output;

pub(crate) use debug_events::run_from_args as run_debug_events;
pub(crate) use doctor::run_doctor;
pub(crate) use output::end_on_closed_pipe;

use anyhow::Result;
use carl::{cache::Cache, config::Config};
use output::CommandOutput;
use std::io::Write;

/// The notice for a quarantined cache. The stderr line and the TUI status show this text.
pub(crate) const CACHE_RECOVERY_NOTICE: &str =
    "Cache was corrupted and has been quarantined. Calendar data will be reloaded from EventKit.";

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

/// Tells the user on stderr that the TUI or command starts from an empty cache.
pub(crate) fn print_cache_recovery_notice() {
    eprintln!("{CACHE_RECOVERY_NOTICE}");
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
