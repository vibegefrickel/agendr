use serde::{Deserialize, Serialize};

/// A calendar as the helper reports it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CalendarInfo {
    /// The calendar id that `EventKit` assigns.
    pub id: String,
    /// The stable `EventKit` source identity. The account title can change, so source-aware
    /// requests use this ID.
    #[serde(default)]
    pub source_id: String,
    /// What the user can change in this calendar.
    #[serde(default)]
    pub permissions: CalendarPermissions,
    /// The name of the calendar.
    pub title: String,
    /// The title of the `EventKit` source. The Calendar Manager groups the calendars by it.
    #[serde(default)]
    pub account: String,
    /// The source type: `Local`, `Exchange`, `CalDAV`, `iCloud`, `Subscribed` or `Birthdays`.
    #[serde(default)]
    pub provider: String,
    /// The color as `#RRGGBB` text. The default is a blue.
    #[serde(default = "default_color")]
    pub color: String,
    /// Whether the user can add or change events in the calendar.
    #[serde(default)]
    pub is_writable: bool,
    /// Whether the views show the events of the calendar.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// The calendar that `EventKit` picks for a new event.
    #[serde(default)]
    pub is_default: bool,
}

/// The changes that the user can make in one calendar.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors independent permission flags of the IPC wire format"
)]
pub struct CalendarPermissions {
    /// Whether the user can add events to the calendar.
    pub can_create_events: bool,
    /// Whether the user can change events of the calendar.
    pub can_modify_events: bool,
    /// Whether the user can change the title and the color of the calendar.
    pub can_modify_metadata: bool,
    /// Whether the user can delete the calendar.
    pub can_delete: bool,
}

/// The error kinds of a calendar management request.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CalendarError {
    /// No calendar has the requested id.
    NotFound,
    /// The user did not give access to the calendars.
    PermissionDenied,
    /// The calendar does not accept changes.
    ReadOnly,
    /// The calendar does not accept a new title or color.
    CannotModifyMetadata,
    /// The calendar does not allow a delete.
    CannotDelete,
    /// No source has the requested id.
    SourceNotFound,
    /// The source does not allow a new calendar.
    SourceUnavailable,
    /// The platform does not support the request.
    Unsupported,
    /// The title is empty or not valid.
    InvalidTitle,
    /// The color is not a valid `#RRGGBB` value.
    InvalidColor,
    /// The helper failed, or a backend error has no calendar error of its own.
    Internal,
}

/// The payload of a failed calendar management request.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CalendarErrorEnvelope {
    /// The kind of the error.
    #[serde(rename = "type")]
    pub kind: CalendarError,
    /// The text of the error for the user. It is empty if the helper sent none.
    #[serde(default)]
    pub message: String,
}

fn default_color() -> String {
    "#5E9EFF".into()
}

const fn default_true() -> bool {
    true
}

/// The calendar management requests that the helper supports.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors independent capability flags of the IPC wire format"
)]
pub struct CalendarCapabilities {
    /// Whether the helper can list the sources.
    pub can_list_sources: bool,
    /// Whether the helper can create a calendar.
    pub can_create: bool,
    /// Whether the helper can change the title and the color of a calendar.
    pub can_update: bool,
    /// Whether the helper can delete a calendar.
    pub can_delete: bool,
    /// Whether the helper can change the color of a calendar.
    pub can_change_color: bool,
}

/// An account that holds calendars, for example iCloud or a local store.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CalendarSource {
    /// The id that `EventKit` assigns to the source.
    pub id: String,
    /// The name of the source.
    pub title: String,
    /// `local`, `exchange`, `caldav`, `icloud`, `subscribed`, `birthdays` or `other`.
    pub source_type: String,
    /// Whether the user can create calendars in the source.
    pub is_writable: bool,
}

/// Asks the helper to create a calendar in a source.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CreateCalendarRequest {
    /// The title of the new calendar.
    pub title: String,
    /// The color of the new calendar as `#RRGGBB` text.
    pub color: String,
    /// The id of the source that holds the new calendar.
    pub source_id: String,
}

/// The `calendar.create` response. It has the same shape as a calendar from discovery.
pub type CreateCalendarResponse = CalendarInfo;

/// Asks the helper to change the title of a calendar.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RenameCalendarRequest {
    /// The id of the calendar to rename.
    pub calendar_id: String,
    /// The new title.
    pub title: String,
}

/// The `calendar.rename` response. Callers replace their old calendar metadata with it in one
/// step.
pub type RenameCalendarResponse = CalendarInfo;

/// Asks the helper to change the color of a calendar. The helper accepts only `#RRGGBB`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SetCalendarColorRequest {
    /// The id of the calendar to change.
    pub calendar_id: String,
    /// The new color as `#RRGGBB` text.
    pub color: String,
}

/// The `calendar.setColor` response: the calendar with its new color.
pub type SetCalendarColorResponse = CalendarInfo;

/// Asks the helper to delete a calendar. The UI gets a confirmation from the user first.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeleteCalendarRequest {
    /// The id of the calendar to delete.
    pub calendar_id: String,
}

/// Names the deleted calendar, so that the client does not depend on an empty reply of the
/// platform.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeleteCalendarResponse {
    /// The id of the deleted calendar.
    pub calendar_id: String,
}

/// Parses a calendar color `#rrggbb`. Calendar colors come from the calendars and the
/// Calendar Manager, not from the configuration.
pub fn parse_hex_color(value: &str) -> Option<(u8, u8, u8)> {
    let hex = value.strip_prefix('#')?;
    // `from_str_radix` accepts a leading sign. Thus each byte must be a hex digit.
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let component = |range| {
        hex.get(range)
            .and_then(|part| u8::from_str_radix(part, 16).ok())
    };
    Some((component(0..2)?, component(2..4)?, component(4..6)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::assert_wire_round_trip;

    fn work_calendar() -> CalendarInfo {
        CalendarInfo {
            id: "calendar-work".into(),
            source_id: "source-icloud".into(),
            permissions: CalendarPermissions {
                can_create_events: true,
                can_modify_events: true,
                can_modify_metadata: false,
                can_delete: false,
            },
            title: "Work".into(),
            account: "iCloud".into(),
            provider: "calDAV".into(),
            color: "#336699".into(),
            is_writable: true,
            enabled: false,
            is_default: false,
        }
    }

    #[test]
    fn calendar_info_round_trips_with_camel_case_fields() {
        assert_wire_round_trip(
            &work_calendar(),
            serde_json::json!({
                "id": "calendar-work",
                "sourceId": "source-icloud",
                "permissions": {
                    "canCreateEvents": true,
                    "canModifyEvents": true,
                    "canModifyMetadata": false,
                    "canDelete": false,
                },
                "title": "Work",
                "account": "iCloud",
                "provider": "calDAV",
                "color": "#336699",
                "isWritable": true,
                "enabled": false,
                "isDefault": false,
            }),
        );
    }

    #[test]
    fn calendar_error_envelope_round_trips_with_a_snake_case_type() {
        assert_wire_round_trip(
            &CalendarErrorEnvelope {
                kind: CalendarError::CannotModifyMetadata,
                message: "Read-only source".into(),
            },
            serde_json::json!({ "type": "cannot_modify_metadata", "message": "Read-only source" }),
        );
    }

    #[test]
    fn calendar_capabilities_and_sources_round_trip() {
        assert_wire_round_trip(
            &CalendarCapabilities {
                can_list_sources: true,
                can_create: true,
                can_update: false,
                can_delete: true,
                can_change_color: false,
            },
            serde_json::json!({
                "canListSources": true,
                "canCreate": true,
                "canUpdate": false,
                "canDelete": true,
                "canChangeColor": false,
            }),
        );
        assert_wire_round_trip(
            &CalendarSource {
                id: "source-local".into(),
                title: "On My Mac".into(),
                source_type: "local".into(),
                is_writable: true,
            },
            serde_json::json!({
                "id": "source-local",
                "title": "On My Mac",
                "sourceType": "local",
                "isWritable": true,
            }),
        );
    }

    #[test]
    fn create_calendar_request_and_delete_response_round_trip() {
        assert_wire_round_trip(
            &CreateCalendarRequest {
                title: "Sport".into(),
                color: "#00AA00".into(),
                source_id: "source-local".into(),
            },
            serde_json::json!({ "title": "Sport", "color": "#00AA00", "sourceId": "source-local" }),
        );
        assert_wire_round_trip(
            &DeleteCalendarResponse {
                calendar_id: "calendar-work".into(),
            },
            serde_json::json!({ "calendarId": "calendar-work" }),
        );
    }

    #[test]
    fn parse_hex_color_accepts_only_hash_and_six_hex_digits() {
        assert_eq!(parse_hex_color("#0aFf10"), Some((0x0a, 0xff, 0x10)));
        for invalid in [
            "#+f+f+f", "#-1-1-1", "#+0ff00", "0aff10", "#0aff1", "#0aff100", "#0aff1g", "#1ä234",
            "##0aff1", " #0aff10", "",
        ] {
            assert_eq!(parse_hex_color(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn rename_calendar_request_uses_stable_camel_case_wire_fields() {
        let request = RenameCalendarRequest {
            calendar_id: "calendar-work".into(),
            title: "Work Renamed".into(),
        };
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            serde_json::json!({
                "calendarId": "calendar-work",
                "title": "Work Renamed",
            })
        );
    }

    #[test]
    fn set_calendar_color_request_uses_stable_camel_case_wire_fields() {
        let request = SetCalendarColorRequest {
            calendar_id: "calendar-work".into(),
            color: "#336699".into(),
        };
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            serde_json::json!({
                "calendarId": "calendar-work",
                "color": "#336699",
            })
        );
    }

    #[test]
    fn delete_calendar_request_uses_stable_camel_case_wire_fields() {
        let request = DeleteCalendarRequest {
            calendar_id: "calendar-delete-test".into(),
        };
        assert_eq!(
            serde_json::to_value(&request).unwrap(),
            serde_json::json!({ "calendarId": "calendar-delete-test" })
        );
    }

    #[test]
    fn calendar_payload_without_optional_fields_gets_the_documented_defaults() {
        let calendar: CalendarInfo = serde_json::from_value(serde_json::json!({
            "id": "calendar-1",
            "title": "Büro",
        }))
        .unwrap();
        assert_eq!(calendar.color, "#5E9EFF");
        assert!(calendar.enabled);
        assert!(!calendar.is_writable);
        assert_eq!(calendar.permissions, CalendarPermissions::default());
        assert_eq!(calendar.source_id, "");
    }
}
