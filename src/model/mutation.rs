use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

use super::{AlarmMutation, EventDraft};

/// The time of a draft. A timed event has instants. An all-day event has floating calendar
/// dates. The legacy variant marks old all-day drafts that lost their dates.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EventTimeInput {
    /// A range of two instants.
    Timed {
        /// The start in UTC.
        start: DateTime<Utc>,
        /// The end in UTC. The end is exclusive.
        end: DateTime<Utc>,
    },
    /// A range of floating calendar dates without a time zone.
    AllDay {
        /// The first date of the range.
        start_date: NaiveDate,
        /// The date after the last day of the range.
        end_date_exclusive: NaiveDate,
    },
    /// An old all-day draft that has only UTC instants. New code uses `AllDay`.
    LegacyAllDayUnknown {
        /// The start in UTC.
        start: DateTime<Utc>,
        /// The end in UTC. The end is exclusive.
        end: DateTime<Utc>,
    },
}

impl EventTimeInput {
    /// Builds a timed range. The end must come after the start.
    pub fn timed(start: DateTime<Utc>, end: DateTime<Utc>) -> Result<Self, String> {
        Self::Timed { start, end }.validated()
    }

    /// Builds an all-day range. The exclusive end date must come after the start date.
    pub fn all_day(start_date: NaiveDate, end_date_exclusive: NaiveDate) -> Result<Self, String> {
        Self::AllDay {
            start_date,
            end_date_exclusive,
        }
        .validated()
    }

    /// Builds an all-day range from UTC instants of an old payload. The instants do not give the
    /// floating dates, so the range does not claim them.
    pub fn legacy_all_day_unknown(
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<Self, String> {
        Self::LegacyAllDayUnknown { start, end }.validated()
    }

    /// If the range is valid, gives it back. Thus each constructor has the rules of `validate`.
    fn validated(self) -> Result<Self, String> {
        self.validate().map(|()| self)
    }

    /// Tells if the range is an all-day range, also a legacy one.
    pub fn is_all_day(&self) -> bool {
        !matches!(self, Self::Timed { .. })
    }

    /// Tells why the range is empty or reversed. A value from serde skips the constructors, so
    /// the callers make sure that it is valid.
    pub fn validate(&self) -> Result<(), String> {
        match self {
            Self::Timed { start, end } | Self::LegacyAllDayUnknown { start, end }
                if end > start =>
            {
                Ok(())
            }
            Self::AllDay {
                start_date,
                end_date_exclusive,
            } if end_date_exclusive > start_date => Ok(()),
            Self::Timed { .. } | Self::LegacyAllDayUnknown { .. } => {
                Err("End must be after start".into())
            }
            Self::AllDay { .. } => Err("All-day end date must be after start date".into()),
        }
    }

    /// Gives the instants of a valid timed range.
    pub fn as_timed_range(&self) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
        match self {
            Self::Timed { start, end } if end > start => Some((*start, *end)),
            _ => None,
        }
    }

    /// Gives the dates of a valid all-day range.
    pub fn as_all_day_range(&self) -> Option<(NaiveDate, NaiveDate)> {
        match self {
            Self::AllDay {
                start_date,
                end_date_exclusive,
            } if end_date_exclusive > start_date => Some((*start_date, *end_date_exclusive)),
            _ => None,
        }
    }

    /// Gives the instants of a valid legacy all-day range.
    pub fn as_legacy_range(&self) -> Option<(DateTime<Utc>, DateTime<Utc>)> {
        match self {
            Self::LegacyAllDayUnknown { start, end } if end > start => Some((*start, *end)),
            _ => None,
        }
    }
}

/// The occurrences of a recurring event that a change in the editor affects.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum EventSpan {
    /// The change affects only the selected occurrence.
    #[default]
    ThisEvent,
    /// The change affects the selected occurrence and all later ones.
    FutureEvents,
}

/// The occurrences that a request changes in a recurring event. It has no default, unlike
/// `EventSpan`, so that each caller chooses a scope.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum RecurrenceMutationScope {
    /// The request affects only the selected occurrence.
    ThisEvent,
    /// The request affects the selected occurrence and all later ones.
    FutureEvents,
}

impl From<RecurrenceMutationScope> for EventSpan {
    fn from(scope: RecurrenceMutationScope) -> Self {
        match scope {
            RecurrenceMutationScope::ThisEvent => Self::ThisEvent,
            RecurrenceMutationScope::FutureEvents => Self::FutureEvents,
        }
    }
}

/// Why the helper refuses an update or a delete before it touches `EventKit`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EventMutationValidationError {
    /// The event recurs, and the request has no scope.
    RecurrenceScopeRequired,
    /// The scope is not one of the two scopes of the protocol.
    UnsupportedRecurrenceScope,
}

impl RecurrenceMutationScope {
    /// Decodes the two scopes that the protocol carries. A request for the entire series fails
    /// and does not become a smaller scope.
    pub fn from_wire(value: &str) -> Result<Self, EventMutationValidationError> {
        match value {
            "thisEvent" => Ok(Self::ThisEvent),
            "futureEvents" => Ok(Self::FutureEvents),
            _ => Err(EventMutationValidationError::UnsupportedRecurrenceScope),
        }
    }
}

/// An update of one event. A recurring event needs a scope. For other events the scope is
/// `None`.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateEventRequest {
    /// The event with its new values.
    pub event: EventDraft,
    /// What the update does with the alarms.
    #[serde(default)]
    pub alarm_mutation: AlarmMutation,
    /// What the update does with the time.
    #[serde(default)]
    pub time_mutation: EventTimeMutation,
    /// The occurrences that the update changes. It is `None` for a single event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_scope: Option<RecurrenceMutationScope>,
}

/// What an update does with the time of the event.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum EventTimeMutation {
    /// Keeps the time of the event.
    Preserve,
    /// Writes new floating dates into an all-day event.
    ReplaceAllDay {
        /// The first date of the all-day event.
        start_date: NaiveDate,
        /// The date after the last day of the all-day event.
        end_date_exclusive: NaiveDate,
    },
    /// Writes the time of the draft, as the timed update always did.
    #[default]
    ReplaceLegacy,
}

impl UpdateEventRequest {
    /// Refuses a recurring update without a scope.
    pub fn validate(&self) -> Result<(), EventMutationValidationError> {
        if !self.event.recurrence.is_empty() && self.recurrence_scope.is_none() {
            return Err(EventMutationValidationError::RecurrenceScopeRequired);
        }
        Ok(())
    }
}

/// A delete of one event. The request holds only the event ID, so the caller tells
/// `validate` whether the event is recurring.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DeleteEventRequest {
    /// The id of the event to delete.
    pub event_id: String,
    /// The occurrences that the delete removes. It is `None` for a single event.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recurrence_scope: Option<RecurrenceMutationScope>,
}

/// The occurrence that a request changes. `EventKit` gets its own identifier and the start of
/// the occurrence, because one identifier names every occurrence of a series.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EventMutationTarget {
    /// The identifier that `EventKit` gives to the event.
    pub provider_id: String,
    /// The calendar id that `EventKit` assigns.
    pub calendar_id: String,
    /// The start of the occurrence in UTC.
    pub occurrence_start: DateTime<Utc>,
}

impl DeleteEventRequest {
    /// Refuses a recurring delete without a scope.
    pub fn validate(&self, is_recurring: bool) -> Result<(), EventMutationValidationError> {
        if is_recurring && self.recurrence_scope.is_none() {
            return Err(EventMutationValidationError::RecurrenceScopeRequired);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::assert_wire_round_trip;
    use crate::model::{RecurrenceFrequency, RecurrenceRule};
    use chrono::{Duration, TimeZone};

    #[test]
    fn update_request_round_trips_with_its_mutation_kinds() {
        let draft = EventDraft::new_in(
            &Utc,
            Utc.with_ymd_and_hms(2026, 9, 10, 8, 30, 0).unwrap(),
            "calendar-1".into(),
            NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        );
        let request = UpdateEventRequest {
            event: draft.clone(),
            alarm_mutation: AlarmMutation::Preserve,
            time_mutation: EventTimeMutation::ReplaceLegacy,
            recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
        };
        assert_wire_round_trip(
            &request,
            serde_json::json!({
                "event": serde_json::to_value(&draft).unwrap(),
                "alarmMutation": { "kind": "preserve" },
                "timeMutation": { "kind": "replaceLegacy" },
                "recurrenceScope": "futureEvents",
            }),
        );
    }

    #[test]
    fn delete_request_and_mutation_target_round_trip() {
        assert_wire_round_trip(
            &DeleteEventRequest {
                event_id: "event-1".into(),
                recurrence_scope: None,
            },
            serde_json::json!({ "eventId": "event-1" }),
        );
        assert_wire_round_trip(
            &EventMutationTarget {
                provider_id: "provider-1".into(),
                calendar_id: "calendar-1".into(),
                occurrence_start: Utc.with_ymd_and_hms(2026, 9, 10, 8, 0, 0).unwrap(),
            },
            serde_json::json!({
                "providerId": "provider-1",
                "calendarId": "calendar-1",
                "occurrenceStart": "2026-09-10T08:00:00Z",
            }),
        );
    }

    #[test]
    fn event_span_round_trips_as_camel_case() {
        assert_wire_round_trip(&EventSpan::ThisEvent, serde_json::json!("thisEvent"));
        assert_wire_round_trip(&EventSpan::FutureEvents, serde_json::json!("futureEvents"));
    }

    #[test]
    fn all_day_time_mutation_uses_the_camel_case_keys_of_the_helper() {
        let mutation = EventTimeMutation::ReplaceAllDay {
            start_date: NaiveDate::from_ymd_opt(2026, 3, 28).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
        };
        let wire = serde_json::to_value(&mutation).unwrap();
        assert_eq!(
            wire,
            serde_json::json!({
                "kind": "replaceAllDay",
                "startDate": "2026-03-28",
                "endDateExclusive": "2026-03-31",
            })
        );
        assert_eq!(
            serde_json::from_value::<EventTimeMutation>(wire).unwrap(),
            mutation
        );
    }

    #[test]
    fn recurrence_mutation_scope_serializes_and_maps_to_event_span() {
        assert_eq!(
            serde_json::to_value(RecurrenceMutationScope::ThisEvent).unwrap(),
            serde_json::json!("thisEvent")
        );
        assert_eq!(
            serde_json::to_value(RecurrenceMutationScope::FutureEvents).unwrap(),
            serde_json::json!("futureEvents")
        );
        assert_eq!(
            EventSpan::from(RecurrenceMutationScope::ThisEvent),
            EventSpan::ThisEvent
        );
        assert_eq!(
            EventSpan::from(RecurrenceMutationScope::FutureEvents),
            EventSpan::FutureEvents
        );
        assert_eq!(
            RecurrenceMutationScope::from_wire("entireSeries"),
            Err(EventMutationValidationError::UnsupportedRecurrenceScope)
        );
    }

    #[test]
    fn mutation_requests_require_scope_only_for_recurring_events() {
        let ordinary = UpdateEventRequest {
            event: EventDraft::new("work".into(), NaiveDate::from_ymd_opt(2026, 12, 1).unwrap()),
            alarm_mutation: AlarmMutation::Preserve,
            time_mutation: EventTimeMutation::ReplaceLegacy,
            recurrence_scope: None,
        };
        assert_eq!(ordinary.validate(), Ok(()));

        let mut recurring = ordinary;
        recurring.event.recurrence = vec![RecurrenceRule {
            frequency: RecurrenceFrequency::Weekly,
            interval: 1,
            days_of_week: vec!["MO".into()],
            occurrence_count: None,
            end_date: None,
        }];
        assert_eq!(
            recurring.validate(),
            Err(EventMutationValidationError::RecurrenceScopeRequired)
        );
        recurring.recurrence_scope = Some(RecurrenceMutationScope::FutureEvents);
        assert_eq!(recurring.validate(), Ok(()));

        let delete = DeleteEventRequest {
            event_id: "event-1".into(),
            recurrence_scope: None,
        };
        assert_eq!(delete.validate(false), Ok(()));
        assert_eq!(
            delete.validate(true),
            Err(EventMutationValidationError::RecurrenceScopeRequired)
        );
    }

    #[test]
    fn timed_event_time_input_round_trips() {
        let time = EventTimeInput::timed(
            "2026-09-10T09:00:00Z".parse().unwrap(),
            "2026-09-10T10:00:00Z".parse().unwrap(),
        )
        .unwrap();
        let encoded = serde_json::to_value(&time).unwrap();
        assert_eq!(encoded["kind"], "timed");
        assert_eq!(
            serde_json::from_value::<EventTimeInput>(encoded).unwrap(),
            time
        );
        assert!(time.as_all_day_range().is_none());
        assert!(time.as_timed_range().is_some());
    }

    #[test]
    fn all_day_event_time_input_round_trips_without_utc_instants() {
        let time = EventTimeInput::all_day(
            NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
        )
        .unwrap();
        let encoded = serde_json::to_value(&time).unwrap();
        assert_eq!(
            encoded,
            serde_json::json!({
                "kind": "allDay",
                "startDate": "2026-09-10",
                "endDateExclusive": "2026-09-13",
            })
        );
        assert!(!encoded.to_string().contains("T00:00:00"));
        assert_eq!(
            serde_json::from_value::<EventTimeInput>(encoded).unwrap(),
            time
        );
        assert!(time.is_all_day());
    }

    #[test]
    fn event_time_input_rejects_empty_or_reversed_ranges() {
        let date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        EventTimeInput::all_day(date, date).unwrap_err();
        EventTimeInput::all_day(date + Duration::days(1), date).unwrap_err();
        let instant: DateTime<Utc> = "2026-09-10T09:00:00Z".parse().unwrap();
        EventTimeInput::timed(instant, instant).unwrap_err();
    }

    #[test]
    fn each_time_input_variant_answers_only_its_own_range_accessor() {
        let start: DateTime<Utc> = "2026-10-25T00:00:00Z".parse().unwrap();
        let end: DateTime<Utc> = "2026-10-26T00:00:00Z".parse().unwrap();
        let date = NaiveDate::from_ymd_opt(2026, 10, 25).unwrap();
        let legacy = EventTimeInput::legacy_all_day_unknown(start, end).unwrap();
        assert!(legacy.is_all_day());
        assert_eq!(legacy.as_legacy_range(), Some((start, end)));
        assert_eq!(legacy.as_timed_range(), None);
        assert_eq!(legacy.validate(), Ok(()));

        let all_day = EventTimeInput::all_day(date, date + Duration::days(1)).unwrap();
        assert_eq!(all_day.as_legacy_range(), None);
        assert_eq!(all_day.as_timed_range(), None);
        assert_eq!(all_day.validate(), Ok(()));

        let timed = EventTimeInput::timed(start, end).unwrap();
        assert!(!timed.is_all_day());
        assert_eq!(timed.as_legacy_range(), None);
        assert_eq!(timed.validate(), Ok(()));
    }

    #[test]
    fn time_input_built_without_its_constructor_still_fails_validation() {
        let instant: DateTime<Utc> = "2026-03-29T01:00:00Z".parse().unwrap();
        let date = NaiveDate::from_ymd_opt(2026, 3, 29).unwrap();
        let timed = EventTimeInput::Timed {
            start: instant,
            end: instant,
        };
        assert_eq!(timed.validate(), Err("End must be after start".into()));
        assert_eq!(timed.as_timed_range(), None);
        let legacy = EventTimeInput::LegacyAllDayUnknown {
            start: instant,
            end: instant - Duration::hours(1),
        };
        assert_eq!(legacy.validate(), Err("End must be after start".into()));
        assert_eq!(legacy.as_legacy_range(), None);
        let all_day = EventTimeInput::AllDay {
            start_date: date,
            end_date_exclusive: date,
        };
        assert_eq!(
            all_day.validate(),
            Err("All-day end date must be after start date".into())
        );
        assert_eq!(all_day.as_all_day_range(), None);
        EventTimeInput::legacy_all_day_unknown(instant, instant).unwrap_err();
    }
}
