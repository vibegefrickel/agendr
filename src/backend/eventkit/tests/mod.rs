mod calendars;
mod decoding;
mod events;
mod failures;
mod lifecycle;
mod payloads;
mod service_path;

use super::*;
use serde_json::Value;
use std::path::PathBuf;
#[cfg(unix)]
use std::{fs, os::unix::fs::PermissionsExt};
use tokio::sync::oneshot;

/// The limit for each wait that covers the first start of a new helper script. macOS examines a
/// new executable file at its first start, and this can take about 6 s. The limit only stops a
/// hang.
#[cfg(unix)]
const FIRST_EXEC_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

#[cfg(unix)]
fn helper_script(body: &str) -> tempfile::NamedTempFile {
    let file = tempfile::NamedTempFile::new().unwrap();
    fs::write(file.path(), format!("#!/bin/sh\n{body}\n")).unwrap();
    let mut permissions = fs::metadata(file.path()).unwrap().permissions();
    permissions.set_mode(0o700);
    fs::set_permissions(file.path(), permissions).unwrap();
    file
}

#[cfg(unix)]
fn helper_with_one_fault(directory: &tempfile::TempDir, faulty_response: &str) -> PathBuf {
    let helper = directory.path().join("helper");
    let state = directory.path().join("fault-sent");
    fs::write(
        &helper,
        format!(
            "#!/bin/sh\nstate={state:?}\nIFS= read -r _line\nif [ -f \"$state\" ]; then\n  printf '%s\\n' '{{\"protocol\":4,\"id\":1,\"result\":[]}}'\nelse\n  : > \"$state\"\n  printf '%s\\n' '{faulty_response}'\nfi\n",
            state = state.display().to_string(),
        ),
    )
    .unwrap();
    let mut permissions = fs::metadata(&helper).unwrap().permissions();
    permissions.set_mode(0o700);
    fs::set_permissions(&helper, permissions).unwrap();
    helper
}

#[cfg(unix)]
async fn wait_for_reconnect(states: &mut broadcast::Receiver<BackendState>) {
    for _ in 0..4 {
        if tokio::time::timeout(FIRST_EXEC_LIMIT, states.recv())
            .await
            .unwrap()
            .unwrap()
            == BackendState::Connected
        {
            return;
        }
    }
    panic!("helper did not reconnect");
}

/// Tells if a process with this ID still runs. A zombie counts as ended, because only the
/// reap of the runtime is missing.
#[cfg(unix)]
fn process_runs(pid: u32) -> bool {
    let output = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let status = String::from_utf8_lossy(&output.stdout);
    let status = status.trim();
    !status.is_empty() && !status.starts_with('Z')
}

/// A helper error line with the given `code` and JSON `message` field.
fn error_line(code: &str, message: &str) -> String {
    format!("{{\"protocol\":4,\"id\":7,\"error\":{{\"code\":\"{code}\",\"message\":{message}}}}}")
}
