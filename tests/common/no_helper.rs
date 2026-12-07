//! A copy of the binary that finds no helper.

use std::path::PathBuf;
use tempfile::{TempDir, tempdir};

/// Copies the binary into an empty folder, so that the test never reaches the real calendars.
///
/// The helper search also looks next to the binary and below the start folder. The function
/// gives the folder, the binary and a config text with a `service_path` that does not exist.
pub(crate) fn binary_without_helper() -> (TempDir, PathBuf, String) {
    let directory = tempdir().unwrap();
    let binary = directory.path().join("agendr");
    std::fs::copy(env!("CARGO_BIN_EXE_agendr"), &binary).unwrap();
    let missing = directory.path().join("missing").join("agendr-service");
    let config = format!("service_path = {:?}\n", missing.display().to_string());
    (directory, binary, config)
}
