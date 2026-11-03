//! The event links that open outside the terminal.

use super::{WorkerTask, WorkerUpdate};
use crate::channel::SendOrDrop as _;

impl WorkerTask {
    /// Event links open in the default macOS handler, outside the terminal.
    pub(super) async fn open_url(&self, url: &str) {
        if !is_openable_link(url) {
            self.updates.send_or_drop(WorkerUpdate::Error(
                "Agendr opens only http, https and mailto links".into(),
            ));
            return;
        }
        let status = tokio::process::Command::new("open")
            .arg("--")
            .arg(url)
            .status()
            .await;
        match status {
            Ok(status) if status.success() => {
                self.updates
                    .send_or_drop(WorkerUpdate::Status("Opened event link".into()));
            }
            Ok(status) => {
                self.updates.send_or_drop(WorkerUpdate::Error(format!(
                    "macOS open exited with {status}"
                )));
            }
            Err(error) => {
                self.updates
                    .send_or_drop(WorkerUpdate::Error(format!("Could not open link: {error}")));
            }
        }
    }
}

/// Accepts only web and mail links. An invite controls the URL, and `open` also starts an
/// app, a `.command` script or an option such as `-a`.
pub(super) fn is_openable_link(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        ["http", "https", "mailto"]
            .iter()
            .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
    })
}
