//! The stdout writer of the commands, and the quiet end after its reader closes the pipe.

use anyhow::Result;
use std::{
    error::Error,
    io::{self, Write},
};

/// Marks a broken pipe on stdout, so that a broken pipe elsewhere still fails the command.
#[derive(Debug, thiserror::Error)]
#[error("the reader closed stdout")]
struct StdoutClosed;

/// Writes the command output. A `BrokenPipe` error from this writer carries `StdoutClosed`.
pub(crate) struct CommandOutput<W>(W);

impl CommandOutput<io::StdoutLock<'static>> {
    /// Locks stdout once, for a synchronous command.
    pub(crate) fn locked() -> Self {
        Self(io::stdout().lock())
    }
}

impl CommandOutput<io::Stdout> {
    /// Locks stdout for each write, so that an async command holds no lock across an `await`.
    pub(crate) fn unlocked() -> Self {
        Self(io::stdout())
    }
}

impl<W: Write> Write for CommandOutput<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf).map_err(mark_closed_stdout)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush().map_err(mark_closed_stdout)
    }
}

/// Adds the `StdoutClosed` mark to a `BrokenPipe` error and keeps all other errors as they are.
fn mark_closed_stdout(error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::BrokenPipe {
        io::Error::new(io::ErrorKind::BrokenPipe, StdoutClosed)
    } else {
        error
    }
}

/// If the reader closes stdout early, as `head` does, ends the command without an error.
///
/// Only a write error from `CommandOutput` matches. A `BrokenPipe` from another source, for
/// example the IPC pipe to a dead helper, still fails the command.
pub(crate) fn end_on_closed_pipe(result: Result<()>) -> Result<()> {
    match result {
        Err(error) if is_closed_stdout(&error) => Ok(()),
        result => result,
    }
}

/// Finds the `StdoutClosed` mark also below the context layers of `anyhow`.
fn is_closed_stdout(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<io::Error>()
        .and_then(io::Error::get_ref)
        .is_some_and(<dyn Error + Send + Sync>::is::<StdoutClosed>)
}

#[cfg(test)]
pub(super) mod tests {
    use super::{CommandOutput, end_on_closed_pipe};
    use anyhow::Context as _;
    use std::io::{self, Write};

    /// A writer where each write fails with the same error kind.
    pub(in crate::cli) struct FailingWriter(pub(in crate::cli) io::ErrorKind);

    impl Write for FailingWriter {
        fn write(&mut self, _buffer: &[u8]) -> io::Result<usize> {
            Err(self.0.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Err(self.0.into())
        }
    }

    /// Writes a helper script that answers each request with the number 7 as its result. The
    /// connect succeeds, and each call fails, because no reply type decodes from a number.
    #[cfg(unix)]
    pub(in crate::cli) fn answering_helper_script(
        directory: &std::path::Path,
    ) -> std::path::PathBuf {
        use std::os::unix::fs::PermissionsExt as _;
        const SCRIPT: &str = r#"#!/bin/sh
while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -E 's/.*"id":([0-9]+).*/\1/')
  printf '%s\n' "{\"protocol\":VERSION,\"id\":$id,\"result\":7}"
done
"#;
        let helper = directory.join("agendr-service");
        std::fs::write(
            &helper,
            SCRIPT.replace(
                "VERSION",
                &agendr::backend::IPC_PROTOCOL_VERSION.to_string(),
            ),
        )
        .unwrap();
        std::fs::set_permissions(&helper, std::fs::Permissions::from_mode(0o700)).unwrap();
        helper
    }

    /// Writes one line through `CommandOutput` into a writer that fails with `kind`.
    fn write_report(kind: io::ErrorKind) -> anyhow::Result<()> {
        let mut out = CommandOutput(FailingWriter(kind));
        writeln!(out, "agendr Doctor").context("writing the report")
    }

    #[test]
    fn a_closed_stdout_ends_the_command_without_an_error() {
        assert!(end_on_closed_pipe(write_report(io::ErrorKind::BrokenPipe)).is_ok());
    }

    /// Flushes `CommandOutput` over a writer that fails with `kind`.
    fn flush_report(kind: io::ErrorKind) -> anyhow::Result<()> {
        let mut out = CommandOutput(FailingWriter(kind));
        out.flush().context("flushing the report")
    }

    #[test]
    fn a_closed_stdout_at_the_flush_ends_the_command_without_an_error() {
        assert!(end_on_closed_pipe(flush_report(io::ErrorKind::BrokenPipe)).is_ok());
    }

    #[test]
    fn other_flush_errors_still_end_the_command_with_an_error() {
        assert!(end_on_closed_pipe(flush_report(io::ErrorKind::PermissionDenied)).is_err());
    }

    #[test]
    fn a_broken_pipe_outside_the_command_output_still_fails_the_command() {
        let helper_write: Result<(), io::Error> = Err(io::ErrorKind::BrokenPipe.into());

        assert!(end_on_closed_pipe(helper_write.context("sending a helper request")).is_err());
    }

    #[test]
    fn other_errors_still_end_the_command_with_an_error() {
        assert!(end_on_closed_pipe(write_report(io::ErrorKind::PermissionDenied)).is_err());
        assert!(end_on_closed_pipe(Err(anyhow::anyhow!("usage"))).is_err());
    }
}
