//! The event links that open outside the terminal.

use std::ffi::OsStr;

use super::{WorkerTask, WorkerUpdate};
use crate::channel::SendOrDrop as _;

impl WorkerTask {
    /// Event links open in the default macOS handler, outside the terminal.
    pub(super) async fn open_url(&self, url: &str) {
        if !is_openable_link(url) {
            self.updates.send_or_drop(WorkerUpdate::Error(
                "agendr opens only http, https and mailto links".into(),
            ));
            return;
        }
        self.updates
            .send_or_drop(open_with(OsStr::new("open"), url).await);
    }
}

/// Tests start another program than `open`, so no test opens a browser or a mail app.
async fn open_with(program: &OsStr, url: &str) -> WorkerUpdate {
    let status = tokio::process::Command::new(program)
        .arg("--")
        .arg(url)
        .status()
        .await;
    match status {
        Ok(status) if status.success() => WorkerUpdate::Status("Opened event link".into()),
        Ok(status) => WorkerUpdate::Error(format!("macOS open exited with {status}")),
        Err(error) => WorkerUpdate::Error(format!("Could not open link: {error}")),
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_program_that_exits_with_success_reports_an_opened_link() {
        let update = open_with(OsStr::new("/usr/bin/true"), "https://example.com").await;
        assert!(matches!(&update, WorkerUpdate::Status(text) if text == "Opened event link"));
    }

    #[tokio::test]
    async fn a_program_that_exits_with_failure_reports_its_exit_status() {
        let update = open_with(OsStr::new("/usr/bin/false"), "https://example.com").await;
        assert!(matches!(
            &update,
            WorkerUpdate::Error(text) if text == "macOS open exited with exit status: 1"
        ));
    }

    #[tokio::test]
    async fn a_program_that_does_not_exist_reports_the_spawn_error() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let program = directory.path().join("missing-open");
        let update = open_with(program.as_os_str(), "https://example.com").await;
        assert!(matches!(
            &update,
            WorkerUpdate::Error(text)
                if text == "Could not open link: No such file or directory (os error 2)"
        ));
    }

    #[tokio::test]
    async fn the_program_gets_the_option_terminator_and_then_the_url() {
        use std::os::unix::fs::PermissionsExt as _;
        let directory = tempfile::tempdir().expect("temporary directory");
        let output = directory.path().join("arguments.txt");
        let program = directory.path().join("record-arguments");
        let script = format!(
            "#!/bin/sh\nfor argument in \"$@\"; do printf '%s\\n' \"$argument\" >> '{}'; done\n",
            output.display()
        );
        std::fs::write(&program, script).expect("write script");
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755))
            .expect("make script executable");
        let url = "https://example.com/?a=1 -a Calculator";
        let update = open_with(program.as_os_str(), url).await;
        assert!(matches!(&update, WorkerUpdate::Status(text) if text == "Opened event link"));
        let recorded = std::fs::read_to_string(&output).expect("recorded arguments");
        assert_eq!(recorded, format!("--\n{url}\n"));
    }
}
