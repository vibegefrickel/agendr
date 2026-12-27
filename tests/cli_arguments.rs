//! Process-level regression: the output and the exit codes of the command-line parser.

#![expect(
    clippy::tests_outside_test_module,
    reason = "an integration test crate holds its tests at the crate root by design"
)]

use std::{
    io,
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::tempdir;
use tracing_subscriber::EnvFilter;

/// Runs agendr with an empty config and an empty data directory in a temporary directory.
fn run(args: &[&str]) -> io::Result<Output> {
    let directory = tempdir()?;
    let config = directory.path().join("config.toml");
    let data = directory.path().join("data");
    std::fs::write(&config, "")?;

    Command::new(env!("CARGO_BIN_EXE_agendr"))
        .args(args)
        .env("AGENDR_CONFIG", &config)
        .env("AGENDR_DATA_DIR", &data)
        .env_remove("AGENDR_LOG")
        .stdin(Stdio::null())
        .output()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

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
    for command in ["doctor", "cache", "config", "--mock"] {
        assert!(help.contains(command), "{command}: {help}");
    }
}

#[test]
fn a_usage_error_ends_with_exit_code_one_and_does_not_start_the_tui() {
    for args in [
        &["calendar"][..],
        &["cache"],
        &["cache", "clear"],
        &["cache", "prune"],
        &["cache", "vacuum"],
        &["debug-events", "2026-10-17"],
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
    let output = run(&["--mock", "cache", "info"]).unwrap();

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(stdout(&output).starts_with("agendr Cache"));
}

/// Runs agendr with `--mock`, the data directory `data` and the `AGENDR_LOG` value `log`.
fn run_with_data(directory: &Path, args: &[&str], log: Option<&str>) -> io::Result<Output> {
    let config = directory.join("config.toml");
    std::fs::write(&config, "")?;
    let mut command = Command::new(env!("CARGO_BIN_EXE_agendr"));
    command
        .arg("--mock")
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
