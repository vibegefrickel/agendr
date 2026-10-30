//! Process-level release regression for disposable-cache recovery.

#![expect(
    unused_crate_dependencies,
    reason = "an integration test links every dependency of the package and uses only some"
)]

use std::{
    path::{Path, PathBuf},
    process::Command,
};
use tempfile::{TempDir, tempdir};

/// Writes a mock config and a corrupt cache, and returns the config and the data directory.
#[expect(
    clippy::unwrap_used,
    reason = "the helper runs only in the tests below, where a failed unwrap is the assertion"
)]
fn corrupt_cache_setup() -> (TempDir, PathBuf, PathBuf) {
    let directory = tempdir().unwrap();
    let config = directory.path().join("config.toml");
    let data = directory.path().join("data");
    std::fs::create_dir(&data).unwrap();
    std::fs::write(&config, "backend = \"mock\"\n").unwrap();
    std::fs::write(data.join("cache.sqlite3"), "not a sqlite database").unwrap();
    (directory, config, data)
}

/// Starts carl with the test config and data directory, and without a `CARL_LOG` filter.
fn carl(config: &Path, data: &Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_carl"));
    command
        .env("CARL_CONFIG", config)
        .env("CARL_DATA_DIR", data)
        .env_remove("CARL_LOG");
    command
}

#[test]
fn mock_doctor_recovers_from_a_corrupted_cache_without_touching_a_provider() {
    let directory = tempdir().unwrap();
    let config = directory.path().join("config.toml");
    let data = directory.path().join("data");
    std::fs::create_dir(&data).unwrap();
    std::fs::write(&config, "backend = \"mock\"\n").unwrap();
    let cache = data.join("cache.sqlite3");
    std::fs::write(&cache, "not a sqlite database").unwrap();
    std::fs::write(format!("{}-wal", cache.display()), "bad wal").unwrap();
    std::fs::write(format!("{}-shm", cache.display()), "bad shm").unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_carl"))
        .args(["doctor", "--mock"])
        .env("CARL_CONFIG", &config)
        .env("CARL_DATA_DIR", &data)
        .output()
        .unwrap();

    assert!(
        output.status.success(),
        "doctor failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stdout).contains("Status: healthy"));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("carl found a corrupt cache and moved it to quarantine: "),
        "{stderr}"
    );
    assert!(stderr.contains(&data.display().to_string()), "{stderr}");
    assert!(
        stderr.contains(". carl reloads the calendar data from EventKit."),
        "{stderr}"
    );
    assert!(cache.is_file());
    assert!(data.read_dir().unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".corrupt.")
    }));
}

#[test]
fn the_recovery_notice_on_a_closed_stderr_does_not_stop_the_command() {
    let (_directory, config, data) = corrupt_cache_setup();
    // The reader closes before carl starts, so each write to stderr fails with `BrokenPipe`.
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    let output = carl(&config, &data)
        .args(["doctor", "--mock"])
        .stderr(writer)
        .output()
        .unwrap();

    assert!(output.status.success(), "status: {}", output.status);
    assert!(String::from_utf8_lossy(&output.stdout).contains("Status: healthy"));
}

/// Runs `carl debug-events` on a fixed day with a refresh of the demo calendars.
fn debug_events(config: &Path, data: &Path) -> Command {
    let mut command = carl(config, data);
    command.args(["debug-events", "2026-10-17", "--refresh", "--mock"]);
    command
}

#[test]
fn carl_log_debug_writes_an_owner_only_log_file_in_the_data_directory() {
    use std::os::unix::fs::PermissionsExt as _;

    let (_directory, config, data) = corrupt_cache_setup();
    let output = debug_events(&config, &data)
        .env("CARL_LOG", "debug")
        .output()
        .unwrap();

    assert!(output.status.success(), "status: {}", output.status);
    let log = data.join("carl.log");
    let mode = std::fs::metadata(&log).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(text.contains("pipeline gap"), "{text}");
    // stderr is a pipe here, not a terminal, so it gets no log lines.
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("pipeline gap"), "{stderr}");
}

#[test]
fn without_carl_log_the_log_file_gets_no_debug_lines() {
    let (_directory, config, data) = corrupt_cache_setup();
    let output = debug_events(&config, &data).output().unwrap();

    assert!(output.status.success(), "status: {}", output.status);
    let text = std::fs::read_to_string(data.join("carl.log")).unwrap();
    assert!(!text.contains("DEBUG") && !text.contains("TRACE"), "{text}");
}

#[test]
fn a_log_file_that_does_not_open_does_not_stop_a_command() {
    let (_directory, config, data) = corrupt_cache_setup();
    // A directory in the place of the log file makes the open fail.
    std::fs::create_dir(data.join("carl.log")).unwrap();
    let output = carl(&config, &data)
        .args(["doctor", "--mock"])
        .output()
        .unwrap();

    assert!(output.status.success(), "status: {}", output.status);
    assert!(String::from_utf8_lossy(&output.stdout).contains("Status: healthy"));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("carl cannot write the log file"),
        "{stderr}"
    );
}
