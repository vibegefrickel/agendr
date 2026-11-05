use crate::model::CalendarError;
use thiserror::Error;

/// A failed backend call. The `Display` text goes to the status line.
#[derive(Debug, Error)]
pub enum BackendError {
    #[error("calendar operation rejected: {0:?}")]
    Calendar(CalendarError),
    #[error("calendar permission was denied")]
    PermissionDenied,
    #[error("calendar item was not found: {0}")]
    NotFound(String),
    #[error("invalid calendar data: {0}")]
    Invalid(String),
    #[error("operation is not supported by EventKit: {0}")]
    Unsupported(String),
    #[error("calendar service is unavailable: {0}")]
    Unavailable(String),
    #[error("calendar service helper exited")]
    HelperExited,
    #[error("calendar service timed out: {0}")]
    Timeout(String),
    #[error("calendar IPC protocol error: {0}")]
    Protocol(ProtocolError),
    #[error("calendar service error: {0}")]
    Service(String),
}

/// A fault of the IPC transport, apart from the calendar errors. It never shows helper output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ProtocolError {
    #[error("malformed JSON response")]
    MalformedJson,
    #[error("unknown message schema")]
    UnknownMessageSchema,
    #[error("{}", version_mismatch_text(*.expected, *.received))]
    VersionMismatch {
        expected: u64,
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
