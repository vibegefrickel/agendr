//! Command-line subcommands and their plain-text output.
#![expect(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "command-line output"
)]

mod debug_events;
mod doctor;

pub(crate) use debug_events::run_from_args as run_debug_events;
pub(crate) use doctor::run_doctor;

use anyhow::Result;
use carl::{cache::Cache, config::Config};

/// Answers `--help` without loading configuration or the cache.
pub(crate) fn print_help() {
    println!(
        "carl {}\n\nUSAGE:\n    carl [--mock]\n    carl doctor [--mock]\n    carl debug-events YYYY-MM-DD [--refresh] [--range-start YYYY-MM-DD --range-end YYYY-MM-DD] [--mock]\n    carl cache <info|vacuum|prune>\n    carl config path\n\nOPTIONS:\n    --mock         Use demo calendars without EventKit\n    doctor         Check configuration, cache, and EventKit connectivity\n    debug-events   Event-pipeline diagnostic for one local calendar day\n    --refresh      Authoritatively refresh the diagnostic/provider range\n    --range-start  Inclusive local provider diagnostic range start\n    --range-end    Exclusive local provider diagnostic range end\n    -h, --help     Print help\n    -V, --version  Print version",
        env!("CARGO_PKG_VERSION")
    );
}

/// Answers `--version` without loading configuration or the cache.
pub(crate) fn print_version() {
    println!("carl {}", env!("CARGO_PKG_VERSION"));
}

/// Answers `config path` before the configuration file exists.
pub(crate) fn print_config_path() {
    println!("{}", Config::path().display());
}

/// Tells the user on stderr that the TUI or command starts from an empty cache.
pub(crate) fn print_cache_recovery_notice() {
    eprintln!(
        "Cache was corrupted and has been quarantined. Calendar data will be reloaded from EventKit."
    );
}

pub(crate) fn run_cache_command(
    command: Option<&str>,
    cache: &Cache,
    config: &Config,
) -> Result<()> {
    match command {
        Some("info") => {
            let stats = cache.stats()?;
            println!(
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
            );
            Ok(())
        }
        Some("vacuum") => {
            cache.vacuum()?;
            println!("Vacuumed {}", cache.path().display());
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
            println!("Pruned {removed} cached events ({before} → {after} bytes)");
            Ok(())
        }
        _ => anyhow::bail!("usage: carl cache <info|vacuum|prune>"),
    }
}
