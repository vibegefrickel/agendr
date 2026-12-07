use crate::model::CalendarError;
use thiserror::Error;

/// A failed backend call. The `Display` text goes to the status line.
#[derive(Debug, Error)]
pub enum BackendError {
    /// The provider rejected a calendar change.
    #[error("calendar operation rejected: {0:?}")]
    Calendar(CalendarError),
    /// The user did not allow calendar access.
    #[error("calendar permission was denied")]
    PermissionDenied,
    /// The calendar or the event does not exist. The text names the id.
    #[error("calendar item was not found: {0}")]
    NotFound(String),
    /// The request holds data that the provider cannot use.
    #[error("invalid calendar data: {0}")]
    Invalid(String),
    /// `EventKit` does not support the operation.
    #[error("operation is not supported by EventKit: {0}")]
    Unsupported(String),
    /// The calendar service cannot run.
    #[error("calendar service is unavailable: {0}")]
    Unavailable(String),
    /// The helper process ended.
    #[error("calendar service helper exited")]
    HelperExited,
    /// The helper did not answer in time.
    #[error("calendar service timed out: {0}")]
    Timeout(String),
    /// The IPC transport failed.
    #[error("calendar IPC protocol error: {0}")]
    Protocol(ProtocolError),
    /// The helper reported an error that has no other variant.
    #[error("calendar service error: {0}")]
    Service(String),
}

/// A fault of the IPC transport, apart from the calendar errors. It never shows helper output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ProtocolError {
    /// The response is not valid JSON.
    #[error("malformed JSON response")]
    MalformedJson,
    /// The message has a schema that agendr does not know.
    #[error("unknown message schema")]
    UnknownMessageSchema,
    /// The protocol version of the helper differs from the version of agendr.
    #[error("{}", version_mismatch_text(*.expected, *.received))]
    VersionMismatch {
        /// The protocol version that agendr speaks.
        expected: u64,
        /// The protocol version that the helper reports. It is `None` if the helper sends none.
        received: Option<u64>,
    },
}

/// Names the protocol of each side and the repair, without Rust debug text.
fn version_mismatch_text(expected: u64, received: Option<u64>) -> String {
    let helper = received.map_or_else(
        || "The helper sends no protocol version.".to_owned(),
        |received| format!("The helper speaks protocol {received}."),
    );
    format!("{helper} agendr needs protocol {expected}. Run `just build` or reinstall agendr.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backend_errors_name_the_failed_part_without_helper_output() {
        let cases = [
            (
                BackendError::Calendar(CalendarError::ReadOnly),
                "calendar operation rejected: ReadOnly",
            ),
            (
                BackendError::PermissionDenied,
                "calendar permission was denied",
            ),
            (
                BackendError::NotFound("event-ü".into()),
                "calendar item was not found: event-ü",
            ),
            (
                BackendError::Invalid("bad".into()),
                "invalid calendar data: bad",
            ),
            (
                BackendError::Unsupported("span".into()),
                "operation is not supported by EventKit: span",
            ),
            (BackendError::HelperExited, "calendar service helper exited"),
            (
                BackendError::Timeout("events".into()),
                "calendar service timed out: events",
            ),
            (
                BackendError::Protocol(ProtocolError::MalformedJson),
                "calendar IPC protocol error: malformed JSON response",
            ),
            (
                BackendError::Service("🙈".into()),
                "calendar service error: 🙈",
            ),
        ];
        for (error, text) in cases {
            assert_eq!(error.to_string(), text);
        }
    }

    #[test]
    fn protocol_errors_name_both_versions_without_debug_text() {
        assert_eq!(
            ProtocolError::UnknownMessageSchema.to_string(),
            "unknown message schema"
        );
        assert_eq!(
            ProtocolError::VersionMismatch {
                expected: 2,
                received: Some(1),
            }
            .to_string(),
            "The helper speaks protocol 1. agendr needs protocol 2. Run `just build` or reinstall agendr."
        );
        assert_eq!(
            ProtocolError::VersionMismatch {
                expected: 2,
                received: None,
            }
            .to_string(),
            "The helper sends no protocol version. agendr needs protocol 2. Run `just build` or reinstall agendr."
        );
    }
}
