//! The event links that open outside the terminal.

use std::{ffi::OsString, io};

use super::{WorkerTask, WorkerUpdate};
use crate::channel::SendOrDrop as _;
use tuilibr::programs;

impl WorkerTask {
    /// Event links open in the default macOS handler, outside the terminal.
    pub(super) async fn open_url(&self, url: &str) {
        if !programs::is_openable_link(url) {
            self.updates.send_or_drop(WorkerUpdate::Error(
                "agendr opens only http, https and mailto links".into(),
            ));
            return;
        }
        self.updates
            .send_or_drop(open_with(OsString::from("open"), url).await);
    }
}

/// Tests start another program than `open`, so no test opens a browser or a mail app. The open
/// waits for the exit of the program, so it runs on a blocking thread.
async fn open_with(program: OsString, url: &str) -> WorkerUpdate {
    let url = url.to_owned();
    let opened = tokio::task::spawn_blocking(move || programs::open(program, url))
        .await
        .map_err(io::Error::from)
        .and_then(|opened| opened);
    match opened {
        Ok(()) => WorkerUpdate::Status("Opened event link".into()),
        Err(error) => WorkerUpdate::Error(format!("Could not open link: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_program_that_exits_with_success_reports_an_opened_link() {
        let update = open_with("/usr/bin/true".into(), "https://example.com").await;
        assert!(matches!(&update, WorkerUpdate::Status(text) if text == "Opened event link"));
    }

    #[tokio::test]
    async fn a_program_that_exits_with_failure_reports_its_exit_status() {
        let update = open_with("/usr/bin/false".into(), "https://example.com").await;
        assert!(matches!(
            &update,
            WorkerUpdate::Error(text)
                if text == "Could not open link: /usr/bin/false exited with status 1"
        ));
    }

    #[tokio::test]
    async fn a_program_that_does_not_exist_reports_the_spawn_error() {
        let directory = tempfile::tempdir().expect("temporary directory");
        let program = directory.path().join("missing-open");
        let update = open_with(program.into_os_string(), "https://example.com").await;
        assert!(matches!(
            &update,
            WorkerUpdate::Error(text)
                if text.starts_with("Could not open link: start ")
                    && text.ends_with("missing-open: No such file or directory (os error 2)")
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
        let update = open_with(program.into_os_string(), url).await;
        assert!(matches!(&update, WorkerUpdate::Status(text) if text == "Opened event link"));
        let recorded = std::fs::read_to_string(&output).expect("recorded arguments");
        assert_eq!(recorded, format!("--\n{url}\n"));
    }
}
