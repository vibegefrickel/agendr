//! The provider-neutral calendar model. The IPC protocol, the cache and the views share these
//! types, so a field change here is a wire format change.

mod alarm;
mod calendar;
mod draft;
mod event;
mod mutation;
mod recurrence;

pub use alarm::{Alarm, AlarmMutation};
pub use calendar::{
    CalendarCapabilities, CalendarError, CalendarErrorEnvelope, CalendarInfo, CalendarPermissions,
    CalendarSource, CreateCalendarRequest, CreateCalendarResponse, DeleteCalendarRequest,
    DeleteCalendarResponse, RenameCalendarRequest, RenameCalendarResponse, SetCalendarColorRequest,
    SetCalendarColorResponse, parse_hex_color,
};
pub use draft::{EventDraft, NamedTimeZone};
pub use event::{
    Attendee, Availability, Event, InvitationResponse, InvitationStatus, TimeZoneProvenance,
};
pub use mutation::{
    DeleteEventRequest, EventMutationTarget, EventMutationValidationError, EventSpan,
    EventTimeInput, EventTimeMutation, RecurrenceMutationScope, UpdateEventRequest,
};
pub use recurrence::{RecurrenceFrequency, RecurrenceRule, weekday_code};

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

/// A half-open UTC interval. The helper fetches timed events in this interval.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct InstantRange {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
}

/// A half-open interval of calendar dates for floating all-day events. The dates have no time
/// zone, because a floating all-day event has none.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CalendarDateRange {
    pub start_date: NaiveDate,
    pub end_date_exclusive: NaiveDate,
}

/// One fetch from the helper. Timed events use `instant_range`. `all_day_range` carries the
/// calendar dates of the same request, because all-day events have no instants.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct FetchRequest {
    pub instant_range: InstantRange,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub all_day_range: Option<CalendarDateRange>,
}

/// The Calendar permission of the helper process.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum AuthorizationStatus {
    FullAccess,
    WriteOnly,
    Denied,
    Restricted,
    #[default]
    NotDetermined,
}

/// The calendars and events that the views draw.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub calendars: Vec<CalendarInfo>,
    pub events: Vec<Event>,
    pub authorization: AuthorizationStatus,
    pub updated_at: Option<DateTime<Utc>>,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            calendars: vec![],
            events: vec![],
            authorization: AuthorizationStatus::NotDetermined,
            updated_at: None,
        }
    }
}

/// Serializes `value`, compares the JSON with `expected` and decodes `expected` back to `value`.
#[cfg(test)]
fn assert_wire_round_trip<T>(value: &T, expected: serde_json::Value)
where
    T: Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    assert_eq!(serde_json::to_value(value).unwrap(), expected);
    assert_eq!(&serde_json::from_value::<T>(expected).unwrap(), value);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorization_status_round_trips_as_camel_case() {
        for (status, wire) in [
            (AuthorizationStatus::FullAccess, "fullAccess"),
            (AuthorizationStatus::WriteOnly, "writeOnly"),
            (AuthorizationStatus::Denied, "denied"),
            (AuthorizationStatus::Restricted, "restricted"),
            (AuthorizationStatus::NotDetermined, "notDetermined"),
        ] {
            assert_wire_round_trip(&status, serde_json::json!(wire));
        }
    }

    #[test]
    fn fetch_request_serializes_distinct_instant_and_calendar_date_ranges() {
        let instant_range = InstantRange {
            start: "2026-09-10T00:00:00Z".parse().unwrap(),
            end: "2026-09-11T00:00:00Z".parse().unwrap(),
        };
        let all_day_range = CalendarDateRange {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
        };
        let combined = FetchRequest {
            instant_range,
            all_day_range: Some(all_day_range),
        };
        assert_eq!(
            serde_json::to_value(&combined).unwrap(),
            serde_json::json!({
                "instantRange": {
                    "start": "2026-09-10T00:00:00Z",
                    "end": "2026-09-11T00:00:00Z",
                },
                "allDayRange": {
                    "startDate": "2026-09-10",
                    "endDateExclusive": "2026-09-11",
                },
            })
        );
        assert_eq!(
            serde_json::from_value::<FetchRequest>(serde_json::to_value(&combined).unwrap())
                .unwrap(),
            combined
        );
    }

    #[test]
    fn timed_only_and_all_day_only_fetch_intents_are_explicit() {
        let instant_range = InstantRange {
            start: "2026-03-28T00:00:00Z".parse().unwrap(),
            end: "2026-03-31T00:00:00Z".parse().unwrap(),
        };
        let timed_only = FetchRequest {
            instant_range,
            all_day_range: None,
        };
        assert_eq!(
            serde_json::to_value(&timed_only).unwrap(),
            serde_json::json!({ "instantRange": { "start": "2026-03-28T00:00:00Z", "end": "2026-03-31T00:00:00Z" } })
        );

        let all_day_only = FetchRequest {
            instant_range: InstantRange {
                start: "1970-01-01T00:00:00Z".parse().unwrap(),
                end: "1970-01-01T00:00:01Z".parse().unwrap(),
            },
            all_day_range: Some(CalendarDateRange {
                start_date: NaiveDate::from_ymd_opt(2026, 3, 28).unwrap(),
                end_date_exclusive: NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
            }),
        };
        assert_eq!(
            serde_json::to_value(&all_day_only).unwrap()["allDayRange"],
            serde_json::json!({ "startDate": "2026-03-28", "endDateExclusive": "2026-03-31" })
        );
    }
}
