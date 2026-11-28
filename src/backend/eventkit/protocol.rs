//! The IPC wire format: the decoder of helper lines and the event payloads of requests.

use super::IPC_PROTOCOL_VERSION;
use crate::backend::{BackendError, ProtocolError};
use crate::model::{CalendarError, EventDraft, instant};
use serde_json::{Map, Value, json};

/// One line from the helper: a store notification or the reply to a request.
pub(super) enum IncomingMessage {
    StoreChanged,
    Response {
        id: u64,
        result: Result<Value, BackendError>,
    },
}

/// Decodes one helper line. A line that does not match the protocol ends the connection.
pub(super) fn decode_message(line: &str) -> Result<IncomingMessage, ProtocolError> {
    #[expect(
        clippy::map_err_ignore,
        reason = "a ProtocolError never carries helper output"
    )]
    let message = serde_json::from_str::<Value>(line).map_err(|_| ProtocolError::MalformedJson)?;
    let object = message
        .as_object()
        .ok_or(ProtocolError::UnknownMessageSchema)?;
    let protocol = object
        .get("protocol")
        .and_then(Value::as_u64)
        .ok_or(ProtocolError::UnknownMessageSchema)?;
    if protocol != IPC_PROTOCOL_VERSION {
        return Err(ProtocolError::VersionMismatch {
            expected: IPC_PROTOCOL_VERSION,
            received: Some(protocol),
        });
    }
    if let Some(notification) = object.get("notification") {
        if notification.as_str() == Some("storeChanged")
            && !object.contains_key("id")
            && !object.contains_key("result")
            && !object.contains_key("error")
        {
            return Ok(IncomingMessage::StoreChanged);
        }
        return Err(ProtocolError::UnknownMessageSchema);
    }

    let id = object
        .get("id")
        .and_then(Value::as_u64)
        .ok_or(ProtocolError::UnknownMessageSchema)?;
    let has_result = object.contains_key("result");
    let has_error = object.contains_key("error");
    if has_result == has_error {
        return Err(ProtocolError::UnknownMessageSchema);
    }
    let result = if has_result {
        Ok(object.get("result").cloned().unwrap_or(Value::Null))
    } else {
        Err(decode_error(object)?)
    };
    Ok(IncomingMessage::Response { id, result })
}

/// Maps the `error` object of a reply to a `BackendError`. The `calendar.*` codes become
/// `BackendError::Calendar`.
fn decode_error(object: &Map<String, Value>) -> Result<BackendError, ProtocolError> {
    let error = object
        .get("error")
        .and_then(Value::as_object)
        .ok_or(ProtocolError::UnknownMessageSchema)?;
    let code = error
        .get("code")
        .and_then(Value::as_str)
        .ok_or(ProtocolError::UnknownMessageSchema)?;
    let text = error
        .get("message")
        .map(|message| message.as_str().ok_or(ProtocolError::UnknownMessageSchema))
        .transpose()?
        .unwrap_or("unknown error")
        .to_owned();
    // The event methods and the `calendar.*` methods both send `unsupported`. The decoder keeps
    // the helper message here, and `call_calendar` gives the calendar meaning.
    let calendar_error = match code {
        "unsupported" => None,
        _ => serde_json::from_value::<CalendarError>(Value::String(code.to_owned())).ok(),
    };
    Ok(match calendar_error {
        Some(error) => BackendError::Calendar(error),
        None => match code {
            "permissionDenied" => BackendError::PermissionDenied,
            "notFound" => BackendError::NotFound(text),
            "unsupported" => BackendError::Unsupported(text),
            "invalid" | "invalidAlarm" => BackendError::Invalid(text),
            _ => BackendError::Service(text),
        },
    })
}

/// The error for a draft that does not serialize as an object. `EventDraft` is a struct, so
/// this error does not occur.
fn draft_not_an_object() -> BackendError {
    BackendError::Invalid("event draft did not serialize as a JSON object".into())
}

/// Builds the event of a `createEvent` request. An all-day draft sends only its floating dates,
/// never a UTC midnight.
pub(super) fn create_event_payload(event: &EventDraft) -> Result<Value, BackendError> {
    let time = match &event.time {
        crate::model::EventTimeInput::Timed { start, end } if end > start => {
            json!({ "kind": "timed", "start": instant::wire(*start), "end": instant::wire(*end) })
        }
        crate::model::EventTimeInput::AllDay {
            start_date,
            end_date_exclusive,
        } if end_date_exclusive > start_date => {
            json!({ "kind": "allDay", "startDate": start_date, "endDateExclusive": end_date_exclusive })
        }
        crate::model::EventTimeInput::LegacyAllDayUnknown { .. } => {
            return Err(BackendError::Invalid(
                "legacy all-day drafts cannot be created without floating date identity".into(),
            ));
        }
        _ => return Err(BackendError::Invalid("invalid event time range".into())),
    };
    let mut payload =
        serde_json::to_value(event).map_err(|error| BackendError::Invalid(error.to_string()))?;
    payload
        .as_object_mut()
        .ok_or_else(draft_not_an_object)?
        .insert("time".into(), time);
    Ok(payload)
}

/// Builds the event of an `updateEvent` request, with the `start`, `end` and `allDay` fields of
/// protocol v4. An all-day date change goes through `timeMutation` instead.
pub(super) fn legacy_update_event_payload(event: &EventDraft) -> Result<Value, BackendError> {
    let (start, end, all_day) = match &event.time {
        crate::model::EventTimeInput::Timed { start, end } => (*start, *end, false),
        crate::model::EventTimeInput::LegacyAllDayUnknown { start, end } => (*start, *end, true),
        crate::model::EventTimeInput::AllDay { .. } => {
            return Err(BackendError::Invalid(
                "typed all-day update must use timeMutation".into(),
            ));
        }
    };
    let mut payload =
        serde_json::to_value(event).map_err(|error| BackendError::Invalid(error.to_string()))?;
    let object = payload.as_object_mut().ok_or_else(draft_not_an_object)?;
    object.remove("time");
    object.insert("start".into(), json!(instant::wire(start)));
    object.insert("end".into(), json!(instant::wire(end)));
    object.insert("allDay".into(), json!(all_day));
    Ok(payload)
}
