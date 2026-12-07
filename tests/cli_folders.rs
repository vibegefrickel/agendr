//! Process-level regression: the XDG folders. Each test sets `HOME` to a temporary folder, so no
//! test reads or writes the files of the user.

#![expect(
    clippy::tests_outside_test_module,
    reason = "an integration test crate holds its tests at the crate root by design"
)]

use std::{
    path::Path,
    process::{Command, Output, Stdio},
};
use tempfile::tempdir;

/// Runs agendr with `home` as the home folder and without an override of a folder.
fn run_at_home(home: &Path, args: &[&str]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_agendr"));
    command.args(args).env("HOME", home).stdin(Stdio::null());
    for variable in [
        "AGENDR_CONFIG",
        "AGENDR_DATA_DIR",
        "AGENDR_LOG",
        "XDG_CONFIG_HOME",
        "XDG_CACHE_HOME",
        "XDG_STATE_HOME",
        "XDG_DATA_HOME",
    ] {
        command.env_remove(variable);
    }
    command.output().unwrap()
}

#[test]
fn config_path_shows_the_xdg_config_file() {
    let home = tempdir().unwrap();

    let output = run_at_home(home.path(), &["config", "path"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        format!(
            "{}\n",
            home.path().join(".config/agendr/config.toml").display()
        )
    );
}

#[test]
fn a_mock_run_leaves_the_real_cache_file_alone() {
    let home = tempdir().unwrap();
    let output = run_at_home(home.path(), &["--mock", "cache", "info"]);
    assert!(output.status.success());
    let cache_folder = home.path().join(".cache/agendr");
    assert!(!cache_folder.join("cache.sqlite3").exists());
    assert!(cache_folder.join("mock-cache.sqlite3").exists());
}
