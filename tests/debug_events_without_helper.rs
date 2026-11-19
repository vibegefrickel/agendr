//! Starts `agendr debug-events` without a helper. The report must end after the local layers.

#![expect(
    clippy::tests_outside_test_module,
    reason = "an integration test crate holds its tests at the crate root by design"
)]

use std::process::Command;
use tempfile::tempdir;

#[test]
fn debug_events_reports_an_unavailable_provider_when_no_helper_exists() {
    // The helper search also looks next to the binary and below the start folder. A copy of the
    // binary in an empty folder finds no helper, so the test never reaches the real calendars.
    let directory = tempdir().unwrap();
    let binary = directory.path().join("agendr");
    std::fs::copy(env!("CARGO_BIN_EXE_agendr"), &binary).unwrap();
    let data = directory.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let missing = directory.path().join("missing").join("agendr-service");
    let config = directory.path().join("config.toml");
    std::fs::write(
        &config,
        format!("service_path = {:?}\n", missing.display().to_string()),
    )
    .unwrap();

    let output = Command::new(&binary)
        .args(["debug-events", "2026-10-17"])
        .current_dir(directory.path())
        .env("AGENDR_CONFIG", &config)
        .env("AGENDR_DATA_DIR", &data)
        .env_remove("AGENDR_SERVICE")
        .env_remove("AGENDR_LOG")
        .output()
        .unwrap();

    assert!(output.status.success(), "status: {}", output.status);
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text
        .lines()
        .find(|line| line.starts_with("EventKit response"))
        .unwrap_or_else(|| panic!("no EventKit line in:\n{text}"));
    let expected = format!(
        "EventKit response              unavailable (calendar service is unavailable: agendr-service not found; searched {}, ",
        missing.display()
    );
    assert!(line.starts_with(&expected), "{line}");
    assert!(!text.contains("EventKit authorization"), "{text}");
}
