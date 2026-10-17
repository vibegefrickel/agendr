#![expect(
    unused_crate_dependencies,
    reason = "an integration test links every dependency of the package and uses only some"
)]

use carl::backend::{CalendarBackend, EventKitBackend};
use std::path::PathBuf;

#[tokio::test]
async fn native_service_answers_the_versioned_json_protocol() {
    let service = std::env::var_os("CARL_SERVICE").map_or_else(
        || PathBuf::from("macos-calendar-service/.build/debug/carl-service"),
        PathBuf::from,
    );
    if !service.is_file() {
        eprintln!("skipping EventKit IPC smoke test; build macos-calendar-service first");
        return;
    }
    let backend = EventKitBackend::connect(Some(&service)).await.unwrap();
    let _status = backend.authorization_status().await.unwrap();
}
