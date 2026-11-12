#![expect(
    unused_crate_dependencies,
    reason = "an integration test links every dependency of the package and uses only some"
)]

use agendr::backend::{CalendarBackend, EventKitBackend};
use std::{path::PathBuf, process::Stdio};

/// The debug helper. If it is not built, `None`, so that the test skips.
#[expect(
    clippy::print_stderr,
    reason = "the test output names the skipped test"
)]
fn built_service() -> Option<PathBuf> {
    let service = std::env::var_os("AGENDR_SERVICE").map_or_else(
        || PathBuf::from("macos-calendar-service/.build/debug/agendr-service"),
        PathBuf::from,
    );
    if service.is_file() {
        Some(service)
    } else {
        eprintln!("skipping EventKit IPC test; build macos-calendar-service first");
        None
    }
}

#[tokio::test]
async fn native_service_answers_the_versioned_json_protocol() {
    let Some(service) = built_service() else {
        return;
    };
    let backend = EventKitBackend::connect(Some(&service)).await.unwrap();
    let _status = backend.authorization_status().await.unwrap();
}

// The self-test makes sure that an update keeps the data that agendr does not edit: recurrence
// details, a floating zone, an unsupported or unchanged availability and an empty title. It also
// tests the denial code of each `calendar.*` method, the rejected occurrence ID and the fetch of
// unknown calendars.
#[test]
fn native_service_update_rules_pass_the_self_test() {
    let Some(service) = built_service() else {
        return;
    };
    let output = std::process::Command::new(service)
        .arg("--self-test")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("self-test ok"),
        "{stdout}"
    );
}

// A copy of the binary in an empty prefix finds no helper next to it. The error must name every
// searched path, so that a broken install shows where agendr looked.
#[test]
fn missing_helper_names_every_searched_path() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path().canonicalize().unwrap();
    let binary = root.join("bin/agendr");
    std::fs::create_dir_all(binary.parent().unwrap()).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_agendr"), &binary).unwrap();
    let configured = root.join("missing/agendr-service");
    let config = root.join("config.toml");
    std::fs::write(
        &config,
        format!("service_path = \"{}\"\n", configured.display()),
    )
    .unwrap();

    let output = std::process::Command::new(&binary)
        .arg("doctor")
        .current_dir(&root)
        .env("AGENDR_CONFIG", &config)
        .env("AGENDR_DATA_DIR", root.join("data"))
        .env_remove("AGENDR_SERVICE")
        .env_remove("AGENDR_LOG")
        .stdin(Stdio::null())
        .output()
        .unwrap();

    let stdout = String::from_utf8_lossy(&output.stdout);
    let backend_line = stdout
        .lines()
        .find(|line| line.starts_with("EventKit backend"))
        .unwrap_or_default();
    assert_eq!(
        backend_line,
        format!(
            "EventKit backend       FAILED: calendar service is unavailable: agendr-service not found; \
             searched {}, {}, {}, macos-calendar-service/.build/release/agendr-service, \
             macos-calendar-service/.build/debug/agendr-service; run `just build` or set \
             service_path in config.toml",
            configured.display(),
            root.join("libexec/agendr/agendr-service").display(),
            root.join("bin/agendr-service").display(),
        ),
        "{stdout}"
    );
}
