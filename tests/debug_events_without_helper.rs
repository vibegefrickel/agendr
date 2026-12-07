//! Starts `agendr debug-events` without a helper. The report must end after the local layers.

#![expect(
    clippy::tests_outside_test_module,
    reason = "an integration test crate holds its tests at the crate root by design"
)]

#[path = "common/no_helper.rs"]
mod no_helper;

use std::process::Command;

#[test]
fn debug_events_reports_an_unavailable_provider_when_no_helper_exists() {
    let (directory, binary, config_text) = no_helper::binary_without_helper();
    let data = directory.path().join("data");
    std::fs::create_dir(&data).unwrap();
    let config = directory.path().join("config.toml");
    std::fs::write(&config, config_text).unwrap();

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
    let missing = directory.path().join("missing").join("agendr-service");
    let expected = format!(
        "EventKit response              unavailable (calendar service is unavailable: agendr-service not found; searched {}, ",
        missing.display()
    );
    assert!(line.starts_with(&expected), "{line}");
    assert!(!text.contains("EventKit authorization"), "{text}");
}
