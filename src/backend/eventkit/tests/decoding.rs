use super::*;
use crate::backend::eventkit::connection::repeatable_connection_error;
use crate::backend::eventkit::protocol::{IncomingMessage, decode_message};

#[cfg(unix)]
#[tokio::test]
async fn structured_calendar_error_decodes_by_code() {
    let helper = helper_script(
        "IFS= read -r _line\nprintf '{\"protocol\":3,\"id\":1,\"error\":{\"code\":\"permission_denied\",\"message\":\"opaque\"}}\\n'",
    );
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    assert!(matches!(
        backend.calendar_sources().await,
        Err(BackendError::Calendar(CalendarError::PermissionDenied))
    ));
}

/// Decodes one helper line that must be a response, and returns its result.
#[expect(
    clippy::panic_in_result_fn,
    reason = "a test helper: the panic is the assertion, and the Result is the decoded response"
)]
fn decoded_result(line: &str) -> Result<Value, BackendError> {
    match decode_message(line) {
        Ok(IncomingMessage::Response { id, result }) => {
            assert_eq!(id, 7, "{line}");
            result
        }
        Ok(IncomingMessage::StoreChanged) => panic!("{line}: expected a response"),
        Err(error) => panic!("{line}: {error}"),
    }
}

/// Decodes one helper line that the decoder must reject, and returns the protocol fault.
fn decoded_fault(line: &str) -> ProtocolError {
    match decode_message(line) {
        Err(error) => error,
        Ok(_) => panic!("{line}: expected a protocol fault"),
    }
}

#[test]
fn store_changed_notification_decodes_only_without_response_fields() {
    assert!(matches!(
        decode_message("{\"protocol\":3,\"notification\":\"storeChanged\"}"),
        Ok(IncomingMessage::StoreChanged)
    ));
    for line in [
        "{\"protocol\":3,\"notification\":\"storeChanged\",\"id\":1}",
        "{\"protocol\":3,\"notification\":\"storeChanged\",\"result\":null}",
        "{\"protocol\":3,\"notification\":\"storeChanged\",\"error\":{}}",
        "{\"protocol\":3,\"notification\":\"calendarChanged\"}",
        "{\"protocol\":3,\"notification\":true}",
    ] {
        assert_eq!(
            decoded_fault(line),
            ProtocolError::UnknownMessageSchema,
            "{line}"
        );
    }
}

#[test]
fn message_envelope_needs_an_object_a_protocol_an_id_and_one_outcome() {
    for (line, expected) in [
        ("", ProtocolError::MalformedJson),
        ("{\"protocol\":3,", ProtocolError::MalformedJson),
        ("[1,2]", ProtocolError::UnknownMessageSchema),
        (
            "{\"id\":7,\"result\":[]}",
            ProtocolError::UnknownMessageSchema,
        ),
        (
            "{\"protocol\":\"2\",\"id\":7,\"result\":[]}",
            ProtocolError::UnknownMessageSchema,
        ),
        (
            "{\"protocol\":3,\"result\":[]}",
            ProtocolError::UnknownMessageSchema,
        ),
        (
            "{\"protocol\":3,\"id\":-7,\"result\":[]}",
            ProtocolError::UnknownMessageSchema,
        ),
        (
            "{\"protocol\":3,\"id\":7}",
            ProtocolError::UnknownMessageSchema,
        ),
        (
            "{\"protocol\":3,\"id\":7,\"result\":[],\"error\":{\"code\":\"x\"}}",
            ProtocolError::UnknownMessageSchema,
        ),
        (
            "{\"protocol\":3,\"id\":7,\"error\":\"denied\"}",
            ProtocolError::UnknownMessageSchema,
        ),
        (
            "{\"protocol\":3,\"id\":7,\"error\":{\"message\":\"no code\"}}",
            ProtocolError::UnknownMessageSchema,
        ),
        (
            &error_line("invalid", "42"),
            ProtocolError::UnknownMessageSchema,
        ),
        (
            "{\"protocol\":2,\"id\":7,\"result\":[]}",
            ProtocolError::VersionMismatch {
                expected: IPC_PROTOCOL_VERSION,
                received: Some(2),
            },
        ),
        (
            "{\"protocol\":4,\"id\":7,\"result\":[]}",
            ProtocolError::VersionMismatch {
                expected: IPC_PROTOCOL_VERSION,
                received: Some(4),
            },
        ),
    ] {
        assert_eq!(decoded_fault(line), expected, "{line}");
    }
}

#[test]
fn null_result_is_a_successful_response() {
    assert_eq!(
        decoded_result("{\"protocol\":3,\"id\":7,\"result\":null}").unwrap(),
        Value::Null
    );
}

#[test]
fn service_error_codes_map_to_typed_backend_errors_and_keep_the_message() {
    assert!(matches!(
        decoded_result(&error_line("permissionDenied", "\"off\"")),
        Err(BackendError::PermissionDenied)
    ));
    assert!(matches!(
        decoded_result(&error_line("notFound", "\"Termin für Jürgen 🎉\"")),
        Err(BackendError::NotFound(text)) if text == "Termin für Jürgen 🎉"
    ));
    for code in ["invalid", "invalidAlarm"] {
        assert!(
            matches!(
                decoded_result(&error_line(code, "\"bad alarm\"")),
                Err(BackendError::Invalid(text)) if text == "bad alarm"
            ),
            "{code}"
        );
    }
    assert!(matches!(
        decoded_result(&error_line("service", "\"boom\"")),
        Err(BackendError::Service(text)) if text == "boom"
    ));
    assert!(matches!(
        decoded_result(&error_line("protocolMismatch", "\"v1\"")),
        Err(BackendError::Service(text)) if text == "v1"
    ));
}

#[test]
fn service_error_without_a_message_reads_unknown_error() {
    assert!(matches!(
        decoded_result("{\"protocol\":3,\"id\":7,\"error\":{\"code\":\"service\"}}"),
        Err(BackendError::Service(text)) if text == "unknown error"
    ));
}

#[test]
fn calendar_domain_error_codes_win_over_the_service_codes() {
    assert!(matches!(
        decoded_result(&error_line("read_only", "\"opaque\"")),
        Err(BackendError::Calendar(CalendarError::ReadOnly))
    ));
    assert!(matches!(
        decoded_result(&error_line("internal", "\"opaque\"")),
        Err(BackendError::Calendar(CalendarError::Internal))
    ));
}

#[test]
fn unsupported_service_error_keeps_the_helper_message() {
    assert!(matches!(
        decoded_result(&error_line("unsupported", "\"RSVP in Calendar.app\"")),
        Err(BackendError::Unsupported(text)) if text == "RSVP in Calendar.app"
    ));
}

#[test]
fn connection_errors_repeat_for_every_waiting_caller() {
    assert!(matches!(
        repeatable_connection_error(&BackendError::HelperExited),
        BackendError::HelperExited
    ));
    assert!(matches!(
        repeatable_connection_error(&BackendError::Protocol(ProtocolError::MalformedJson)),
        BackendError::Protocol(ProtocolError::MalformedJson)
    ));
    assert!(matches!(
        repeatable_connection_error(&BackendError::Unavailable("pipe".into())),
        BackendError::Unavailable(text) if text == "pipe"
    ));
}

#[test]
fn a_calendar_decodes_its_default_flag_and_a_missing_flag_as_false() {
    let calendar = |json: &str| serde_json::from_str::<CalendarInfo>(json).unwrap();
    assert!(calendar(r#"{"id":"a","title":"A","isDefault":true}"#).is_default);
    assert!(!calendar(r#"{"id":"a","title":"A","isDefault":false}"#).is_default);
    assert!(!calendar(r#"{"id":"a","title":"A"}"#).is_default);
}
