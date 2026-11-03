#![expect(
    unused_crate_dependencies,
    reason = "an integration test links every dependency of the package and uses only some"
)]

use carl::backend::{CalendarBackend, EventKitBackend};
use std::{path::PathBuf, process::Stdio};

/// The debug helper, or `None` if it is not built, so that the test skips.
#[expect(
    clippy::print_stderr,
    reason = "the test output names the skipped test"
)]
fn built_service() -> Option<PathBuf> {
    let service = std::env::var_os("CARL_SERVICE").map_or_else(
        || PathBuf::from("macos-calendar-service/.build/debug/carl-service"),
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

// The self-test checks that an update keeps the data that carl does not edit: recurrence
// details, a floating zone, an unsupported or unchanged availability and an empty title. It also
// checks the denial code of each `calendar.*` method, the rejected occurrence ID and the fetch of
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
