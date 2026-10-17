//! Process-level regression: the output and the exit codes of the command-line parser.

#![expect(
    unused_crate_dependencies,
    reason = "an integration test links every dependency of the package and uses only some"
)]

use std::{
    io,
    process::{Command, Output, Stdio},
};
use tempfile::tempdir;

/// Runs carl with a mock config and an empty data directory in a temporary directory.
fn run(args: &[&str]) -> io::Result<Output> {
    let directory = tempdir()?;
    let config = directory.path().join("config.toml");
    let data = directory.path().join("data");
    std::fs::write(&config, "backend = \"mock\"\n")?;

    Command::new(env!("CARGO_BIN_EXE_carl"))
        .args(args)
        .env("CARL_CONFIG", &config)
        .env("CARL_DATA_DIR", &data)
        .env_remove("CARL_LOG")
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
            format!("carl {}\n", env!("CARGO_PKG_VERSION"))
        );
        assert_eq!(stderr(&output), "");
    }
}

#[test]
fn help_goes_to_stdout_with_exit_code_zero() {
    let output = run(&["--help"]).unwrap();

    assert_eq!(output.status.code(), Some(0));
    let help = stdout(&output);
    assert!(help.contains("Usage: carl [OPTIONS] [COMMAND]"), "{help}");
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
        assert!(stderr(&output).contains("Usage: carl"), "{args:?}");
    }
}

#[test]
fn config_path_shows_the_configuration_file() {
    let directory = tempdir().unwrap();
    let config = directory.path().join("missing.toml");

    let output = Command::new(env!("CARGO_BIN_EXE_carl"))
        .args(["config", "path"])
        .env("CARL_CONFIG", &config)
        .env("CARL_DATA_DIR", directory.path().join("data"))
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
    assert!(stdout(&output).starts_with("Carl Cache"));
}
