//! Process-level regression: the output and the exit codes of the command-line parser.

#![expect(
    clippy::tests_outside_test_module,
    reason = "an integration test crate holds its tests at the crate root by design"
)]

use agendr::{cache::Cache, model::Event};
use jiff::{SignedDuration, Timestamp};
use std::{
    io,
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::tempdir;
use tracing_subscriber::EnvFilter;

/// Runs agendr with a mock config and an empty data directory in a temporary directory.
fn run(args: &[&str]) -> io::Result<Output> {
    let directory = tempdir()?;
    let config = directory.path().join("config.toml");
    let data = directory.path().join("data");
    std::fs::write(&config, "backend = \"mock\"\n")?;

    Command::new(env!("CARGO_BIN_EXE_agendr"))
        .args(args)
        .env("AGENDR_CONFIG", &config)
        .env("AGENDR_DATA_DIR", &data)
        .env_remove("AGENDR_LOG")
        .stdin(Stdio::null())
        .output()
}

/// The stdout of a command as text.
fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The stderr of a command as text.
fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn version_prints_exactly_the_name_and_the_version() {
    for flag in ["--version", "-V"] {
        let output = run(&[flag]).unwrap();

        assert_eq!(output.status.code(), Some(0));
        assert_eq!(
            stdout(&output),
            format!("agendr {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(stderr(&output), "");
    }
}

#[test]
fn help_goes_to_stdout_with_exit_code_zero() {
    let output = run(&["--help"]).unwrap();

    assert_eq!(output.status.code(), Some(0));
    let help = stdout(&output);
    assert!(help.contains("Usage: agendr [OPTIONS] [COMMAND]"), "{help}");
    for command in ["doctor", "debug-events", "cache", "config", "--mock"] {
        assert!(help.contains(command), "{command}: {help}");
    }
}

#[test]
fn a_bad_date_ends_with_exit_code_one_and_names_the_format() {
    let output = run(&["debug-events", "2026-13-01", "--mock"]).unwrap();

    assert_eq!(output.status.code(), Some(1));
    let error = stderr(&output);
    assert!(error.contains("the date must use YYYY-MM-DD"), "{error}");
    assert_eq!(stdout(&output), "");
}

#[test]
fn a_range_end_before_the_range_start_ends_with_exit_code_one() {
    let output = run(&[
        "debug-events",
        "2026-10-17",
        "--range-start",
        "2026-10-20",
        "--range-end",
        "2026-10-19",
        "--mock",
    ])
    .unwrap();

    assert_eq!(output.status.code(), Some(1));
    let error = stderr(&output);
    assert!(
        error.contains("--range-end must be after --range-start"),
        "{error}"
    );
}

#[test]
fn a_usage_error_ends_with_exit_code_one_and_does_not_start_the_tui() {
    for args in [
        &["calendar"][..],
        &["cache"],
        &["cache", "clear"],
        &["config"],
    ] {
        let output = run(args).unwrap();

        assert_eq!(output.status.code(), Some(1), "{args:?}");
        assert!(stderr(&output).contains("Usage: agendr"), "{args:?}");
    }
}

#[test]
fn config_path_shows_the_configuration_file() {
    let directory = tempdir().unwrap();
    let config = directory.path().join("missing.toml");

    let output = Command::new(env!("CARGO_BIN_EXE_agendr"))
        .args(["config", "path"])
        .env("AGENDR_CONFIG", &config)
        .env("AGENDR_DATA_DIR", directory.path().join("data"))
        .output()
        .unwrap();

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(stdout(&output), format!("{}\n", config.display()));
    assert!(!directory.path().join("data").exists());
}

#[test]
fn cache_info_reports_the_mock_cache() {
    let output = run(&["cache", "info"]).unwrap();

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stdout(&output).starts_with("agendr Cache"));
}

/// Runs agendr with a mock config, the data directory `data` and the `AGENDR_LOG` value `log`.
fn run_with_data(directory: &Path, args: &[&str], log: Option<&str>) -> io::Result<Output> {
    let config = directory.join("config.toml");
    std::fs::write(&config, "backend = \"mock\"\n")?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_agendr"));
    command
        .args(args)
        .env("AGENDR_CONFIG", &config)
        .env("AGENDR_DATA_DIR", directory.join("data"))
        .env_remove("AGENDR_LOG")
        .stdin(Stdio::null());
    if let Some(log) = log {
        command.env("AGENDR_LOG", log);
    }
    command.output()
}

/// Gives a cached event that starts `days` days from now, with the identity `id`.
fn cached_event(id: &str, days: i64) -> serde_json::Result<Event> {
    let start = Timestamp::now() + SignedDuration::from_hours(24 * days);
    serde_json::from_value(serde_json::json!({
        "id": id,
        "calendarId": "work",
        "title": "Fixture",
        "notes": "x".repeat(2000),
        "start": start,
        "end": start + SignedDuration::from_hours(1),
    }))
}

/// Gives the path of the cache file in the data directory of `run_with_data`.
fn cache_path(directory: &Path) -> io::Result<std::path::PathBuf> {
    let data = directory.join("data");
    std::fs::create_dir_all(&data)?;
    Ok(data.join("mock-cache.sqlite3"))
}

#[test]
fn cache_vacuum_gives_the_free_pages_back_and_names_the_cache_file() {
    let directory = tempdir().unwrap();
    let path = cache_path(directory.path()).unwrap();
    let before = {
        let cache = Cache::open(&path).unwrap();
        let (start, end) = (
            Timestamp::now(),
            Timestamp::now() + SignedDuration::from_hours(30 * 24),
        );
        let events: Vec<Event> = (0..200)
            .map(|index| cached_event(&format!("event-{index}"), index % 30).unwrap())
            .collect();
        cache.replace_events(start, end, &events).unwrap();
        // The second fetch removes every event, so their pages stay free in the file.
        cache.replace_events(start, end, &[]).unwrap();
        drop(cache);
        std::fs::metadata(&path).unwrap().len()
    };

    let output = run_with_data(directory.path(), &["cache", "vacuum"], None).unwrap();

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), format!("Vacuumed {}\n", path.display()));
    assert_eq!(stderr(&output), "");
    let after = std::fs::metadata(&path).unwrap().len();
    assert!(after * 4 < before, "{before} -> {after} bytes");
}

#[test]
fn cache_prune_removes_only_the_events_outside_the_retention_window_and_shrinks_the_file() {
    let directory = tempdir().unwrap();
    let path = cache_path(directory.path()).unwrap();
    let before = {
        let cache = Cache::open(&path).unwrap();
        let now = Timestamp::now();
        // The default window keeps 365 days back and 730 days ahead.
        let events = [
            cached_event("too-old", -400).unwrap(),
            cached_event("kept-past", -300).unwrap(),
            cached_event("kept-future", 500).unwrap(),
            cached_event("too-new", 800).unwrap(),
        ];
        cache
            .replace_events(
                now - SignedDuration::from_hours(500 * 24),
                now + SignedDuration::from_hours(900 * 24),
                &events,
            )
            .unwrap();
        assert_eq!(cache.stats().unwrap().event_count, 4);
        drop(cache);
        std::fs::metadata(&path).unwrap().len()
    };

    let output = run_with_data(directory.path(), &["cache", "prune"], None).unwrap();

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    let sizes = text
        .strip_prefix("Pruned 2 cached events (")
        .and_then(|rest| rest.strip_suffix(" bytes)\n"))
        .and_then(|rest| rest.split_once(" → "))
        .unwrap_or_else(|| panic!("{text}"));
    assert_eq!(sizes.0, before.to_string());
    // The prune gives the pages of the deleted rows back, so the file shrinks.
    let after = std::fs::metadata(&path).unwrap().len();
    assert_eq!(sizes.1, after.to_string());
    assert!(after < before, "{text}");
    let snapshot = Cache::open(&path).unwrap().load_snapshot().unwrap();
    let mut kept: Vec<&str> = snapshot
        .events
        .iter()
        .map(|event| event.id.as_str())
        .collect();
    kept.sort_unstable();
    assert_eq!(kept, ["kept-future", "kept-past"]);
}

#[test]
fn an_invalid_agendr_log_logs_one_warning_with_the_parse_error() {
    let directory = tempdir().unwrap();
    let output = run_with_data(directory.path(), &["cache", "info"], Some("agendr=loud")).unwrap();

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let log = std::fs::read_to_string(directory.path().join("data").join("agendr.log")).unwrap();
    let error = EnvFilter::try_new("agendr=loud").unwrap_err();
    let lines: Vec<&str> = log
        .lines()
        .map(|line| line.split_once(' ').map_or(line, |(_, rest)| rest))
        .collect();
    assert_eq!(
        lines,
        [format!(
            " WARN agendr::cli: AGENDR_LOG is invalid, agendr logs warnings and errors only error={error}"
        )]
    );
}
