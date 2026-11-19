//! Process-level regression: command output to a closed pipe ends quietly.

#![expect(
    clippy::tests_outside_test_module,
    reason = "an integration test crate holds its tests at the crate root by design"
)]

use std::{
    io,
    process::{Command, Output, Stdio},
};
use tempfile::tempdir;

/// Runs a command whose stdout reader is gone before the first write, as with `| head -0`.
///
/// The reader closes the pipe before agendr writes. Thus each write fails with `EPIPE`, and the
/// result does not depend on the speed of the two processes.
fn run_with_early_closed_stdout(args: &[&str]) -> io::Result<Output> {
    let directory = tempdir()?;
    let config = directory.path().join("config.toml");
    let data = directory.path().join("data");
    std::fs::create_dir(&data)?;
    std::fs::write(&config, "backend = \"mock\"\n")?;

    let mut child = Command::new(env!("CARGO_BIN_EXE_agendr"))
        .args(args)
        .env("AGENDR_CONFIG", &config)
        .env("AGENDR_DATA_DIR", &data)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    drop(child.stdout.take());
    child.wait_with_output()
}

/// Asserts the quiet end: exit code 0 and no panic or pipe error on stderr.
fn assert_quiet_end(output: &Output) {
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("panicked"), "stderr: {stderr}");
    assert!(!stderr.contains("Broken pipe"), "stderr: {stderr}");
    assert_eq!(output.status.code(), Some(0), "stderr: {stderr}");
}

#[test]
fn debug_events_ends_quietly_when_the_reader_closes_stdout() {
    let output = run_with_early_closed_stdout(&["debug-events", "2026-10-17", "--mock"]).unwrap();

    assert_quiet_end(&output);
}

#[test]
fn doctor_ends_quietly_when_the_reader_closes_stdout() {
    let output = run_with_early_closed_stdout(&["doctor", "--mock"]).unwrap();

    assert_quiet_end(&output);
}

#[test]
fn help_ends_quietly_when_the_reader_closes_stdout() {
    for flag in ["--help", "-h"] {
        let output = run_with_early_closed_stdout(&[flag]).unwrap();

        assert_quiet_end(&output);
    }
}

#[test]
fn version_ends_quietly_when_the_reader_closes_stdout() {
    let output = run_with_early_closed_stdout(&["--version"]).unwrap();

    assert_quiet_end(&output);
}

#[test]
fn config_path_ends_quietly_when_the_reader_closes_stdout() {
    let output = run_with_early_closed_stdout(&["config", "path"]).unwrap();

    assert_quiet_end(&output);
}
