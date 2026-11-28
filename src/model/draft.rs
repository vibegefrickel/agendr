use jiff::{SignedDuration, Timestamp, ZonedDateTime, civil::Date, tz::TimeZone};
use serde::{Deserialize, Serialize};

use super::{Alarm, Availability, EventTimeInput, RecurrenceRule, instant, local_time};

/// The editable fields of a new or changed event, as the create and update requests send them.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EventDraft {
    /// The `EventKit` lookup identifier for an update. It is not the occurrence identity in
    /// `Event::id`.
    pub id: Option<String>,
    /// The identity of the occurrence that the user edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence_id: Option<String>,
    /// The start of the occurrence that the user edits, in UTC.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "instant::serde_wire::option"
    )]
    pub occurrence_start: Option<Timestamp>,
    /// The calendar id of the occurrence that the user edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub occurrence_calendar_id: Option<String>,
    /// The calendar id that `EventKit` assigns.
    pub calendar_id: String,
    /// The title of the event.
    pub title: String,
    /// The start and the end, or the days of an all-day event.
    pub time: EventTimeInput,
    /// The place of the event.
    pub location: String,
    /// The free text notes of the event.
    pub notes: String,
    /// The link of the event.
    pub url: String,
    /// The name of the time zone of the event, for example `Europe/Berlin`.
    pub time_zone: String,
    /// Whether the event shows the user as busy or free.
    pub availability: Availability,
    /// The new attendees. agendr always sends an empty list. The helper refuses others, because
    /// `EventKit` cannot add attendees.
    pub attendees: Vec<String>,
    /// The alarms of the event.
    pub alarms: Vec<Alarm>,
    /// The repeat rules of the event.
    pub recurrence: Vec<RecurrenceRule>,
}

impl<'de> Deserialize<'de> for EventDraft {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        /// The draft on the wire. Old drafts have `start`, `end` and `allDay` instead of `time`.
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Wire {
            id: Option<String>,
            #[serde(default)]
            occurrence_id: Option<String>,
            #[serde(default, with = "instant::serde_wire::option")]
            occurrence_start: Option<Timestamp>,
            #[serde(default)]
            occurrence_calendar_id: Option<String>,
            calendar_id: String,
            title: String,
            #[serde(default)]
            time: Option<EventTimeInput>,
            #[serde(default, with = "instant::serde_wire::option")]
            start: Option<Timestamp>,
            #[serde(default, with = "instant::serde_wire::option")]
            end: Option<Timestamp>,
            #[serde(default)]
            all_day: bool,
            #[serde(default)]
            location: String,
            #[serde(default)]
            notes: String,
            #[serde(default)]
            url: String,
            #[serde(default)]
            time_zone: String,
            #[serde(default)]
            availability: Availability,
            #[serde(default)]
            attendees: Vec<String>,
            #[serde(default)]
            alarms: Vec<Alarm>,
            #[serde(default)]
            recurrence: Vec<RecurrenceRule>,
        }

        let wire = Wire::deserialize(deserializer)?;
        let time = if let Some(time) = wire.time {
            time
        } else {
            let start = wire
                .start
                .ok_or_else(|| serde::de::Error::missing_field("time"))?;
            let end = wire
                .end
                .ok_or_else(|| serde::de::Error::missing_field("time"))?;
            if wire.all_day {
                EventTimeInput::legacy_all_day_unknown(start, end)
            } else {
                EventTimeInput::timed(start, end)
            }
            .map_err(serde::de::Error::custom)?
        };
        Ok(Self {
            id: wire.id,
            occurrence_id: wire.occurrence_id,
            occurrence_start: wire.occurrence_start,
            occurrence_calendar_id: wire.occurrence_calendar_id,
            calendar_id: wire.calendar_id,
            title: wire.title,
            time,
            location: wire.location,
            notes: wire.notes,
            url: wire.url,
            time_zone: wire.time_zone,
            availability: wire.availability,
            attendees: wire.attendees,
            alarms: wire.alarms,
            recurrence: wire.recurrence,
        })
    }
}

/// Chooses the start of a new event: today the next full hour, on another day 09:00. If 09:00
/// is ambiguous or does not exist in the zone, the next full hour applies.
fn draft_start(time_zone: &TimeZone, now: &ZonedDateTime, date: Date) -> ZonedDateTime {
    let later = now + SignedDuration::from_hours(1);
    let next_hour = local_time::resolve(time_zone, later.date().at(later.hour(), 0, 0, 0))
        .single()
        .unwrap_or_else(|| later.clone());
    if date == now.date() {
        next_hour
    } else {
        local_time::resolve(time_zone, date.at(9, 0, 0, 0))
            .single()
            .unwrap_or(next_hour)
    }
}

impl EventDraft {
    /// Builds a one-hour draft on `date` in `zone` at the instant `now`. Thus tests and a fixed
    /// clock do not depend on the machine or the wall clock.
    pub fn new_in(zone: &TimeZone, now: Timestamp, calendar_id: String, date: Date) -> Self {
        let now = now.to_zoned_datetime(zone.clone());
        let start_local = draft_start(zone, &now, date);
        Self {
            id: None,
            occurrence_id: None,
            occurrence_start: None,
            occurrence_calendar_id: None,
            calendar_id,
            title: String::new(),
            // A one-hour event always ends after its start, so the `Timed` range is valid.
            time: EventTimeInput::Timed {
                start: start_local.timestamp(),
                end: start_local.timestamp() + SignedDuration::from_hours(1),
            },
            location: String::new(),
            notes: String::new(),
            url: String::new(),
            time_zone: local_time::zone_name(zone),
            availability: Availability::Busy,
            attendees: vec![],
            alarms: vec![],
            recurrence: vec![],
        }
    }
}

#[cfg(test)]
impl EventDraft {
    /// Builds a draft in Berlin at a fixed instant, so that a test reads no clock.
    pub fn new_fixed(calendar_id: String, date: Date) -> Self {
        let now = crate::test_time::utc(2026, 1, 15, 8, 0, 0);
        Self::new_in(&crate::test_time::berlin(), now, calendar_id, date)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_time::{berlin, santiago, utc, zoned};
    use jiff::civil::date;

    #[test]
    fn draft_round_trips_with_camel_case_fields() {
        let draft = EventDraft {
            id: Some("provider-1".into()),
            occurrence_id: Some("event-1".into()),
            occurrence_start: Some(utc(2026, 9, 10, 8, 0, 0)),
            occurrence_calendar_id: Some("calendar-1".into()),
            calendar_id: "calendar-2".into(),
            title: "Planning".into(),
            time: EventTimeInput::timed(utc(2026, 9, 10, 9, 0, 0), utc(2026, 9, 10, 10, 0, 0))
                .unwrap(),
            location: "Room 2".into(),
            notes: "Agenda".into(),
            url: "https://example.com".into(),
            time_zone: "Europe/Berlin".into(),
            availability: Availability::Free,
            attendees: vec!["juergen@example.com".into()],
            alarms: vec![],
            recurrence: vec![],
        };
        crate::model::assert_wire_round_trip(
            &draft,
            serde_json::json!({
                "id": "provider-1",
                "occurrenceId": "event-1",
                "occurrenceStart": "2026-09-10T08:00:00Z",
                "occurrenceCalendarId": "calendar-1",
                "calendarId": "calendar-2",
                "title": "Planning",
                "time": {
                    "kind": "timed",
                    "start": "2026-09-10T09:00:00Z",
                    "end": "2026-09-10T10:00:00Z",
                },
                "location": "Room 2",
                "notes": "Agenda",
                "url": "https://example.com",
                "timeZone": "Europe/Berlin",
                "availability": "free",
                "attendees": ["juergen@example.com"],
                "alarms": [],
                "recurrence": [],
            }),
        );
    }

    #[test]
    fn old_all_day_draft_decodes_as_explicit_legacy_unknown_time() {
        let draft: EventDraft = serde_json::from_value(serde_json::json!({
            "calendarId": "work",
            "title": "Old all-day draft",
            "start": "2026-09-10T00:00:00Z",
            "end": "2026-09-11T00:00:00Z",
            "allDay": true,
        }))
        .unwrap();
        assert!(matches!(
            draft.time,
            EventTimeInput::LegacyAllDayUnknown { .. }
        ));
        assert!(draft.time.as_all_day_range().is_none());
    }

    #[test]
    fn draft_start_one_hour_before_dst_gap_is_valid() {
        let time_zone = santiago();
        // DST starts on 2024-09-08 at 00:00. The local hour 00:00..01:00 does not exist.
        let now = zoned(&time_zone, date(2024, 9, 7).at(23, 0, 0, 0));
        let start = draft_start(&time_zone, &now, now.date());
        assert_eq!(start, zoned(&time_zone, date(2024, 9, 8).at(1, 0, 0, 0)));
    }

    #[test]
    fn draft_start_rounds_normal_time_to_next_full_hour() {
        let time_zone = santiago();
        let now = zoned(&time_zone, date(2024, 9, 10).at(14, 23, 17, 0));
        let start = draft_start(&time_zone, &now, now.date());
        assert_eq!(start.minute(), 0);
        assert_eq!(start.second(), 0);
        assert_eq!(start.nanosecond(), 0);
        assert!(start >= now);
        assert!(start < now + SignedDuration::from_hours(1));
    }

    #[test]
    fn draft_payload_without_time_or_legacy_instants_is_rejected() {
        let missing_end = serde_json::from_value::<EventDraft>(serde_json::json!({
            "calendarId": "work",
            "title": "Ohne Ende",
            "start": "2026-09-10T09:00:00Z",
        }));
        assert!(
            missing_end
                .unwrap_err()
                .to_string()
                .contains("missing field `time`")
        );
        let missing_both = serde_json::from_value::<EventDraft>(serde_json::json!({
            "calendarId": "work",
            "title": "Ohne Zeit",
        }));
        missing_both.unwrap_err();
        let reversed = serde_json::from_value::<EventDraft>(serde_json::json!({
            "calendarId": "work",
            "title": "Rückwärts",
            "start": "2026-09-10T10:00:00Z",
            "end": "2026-09-10T09:00:00Z",
        }));
        assert!(
            reversed
                .unwrap_err()
                .to_string()
                .contains("End must be after start")
        );
    }

    #[test]
    fn draft_payload_with_legacy_timed_instants_decodes_as_timed() {
        let draft: EventDraft = serde_json::from_value(serde_json::json!({
            "id": "provider-1",
            "calendarId": "work",
            "title": "Café ☕",
            "start": "2026-09-10T09:00:00Z",
            "end": "2026-09-10T10:00:00Z",
        }))
        .unwrap();
        assert!(matches!(draft.time, EventTimeInput::Timed { .. }));
        assert_eq!(draft.title, "Café ☕");
        assert_eq!(draft.availability, Availability::Busy);
    }

    #[test]
    fn draft_in_a_given_zone_starts_at_nine_and_stores_the_zone_name() {
        let zone = santiago();
        let date = date(2099, 1, 14);
        let now = utc(2098, 6, 1, 12, 0, 0);
        let draft = EventDraft::new_in(&zone, now, "work".into(), date);
        assert_eq!(draft.time_zone, "America/Santiago");
        let EventTimeInput::Timed { start, end } = draft.time else {
            panic!("a new draft is timed");
        };
        let local_start = start.to_zoned_datetime(zone);
        assert_eq!(local_start.date(), date);
        assert_eq!((local_start.hour(), local_start.minute()), (9, 0));
        assert_eq!(end - start, SignedDuration::from_hours(1));
        assert_eq!(
            EventDraft::new_in(&TimeZone::UTC, now, "work".into(), date).time_zone,
            "UTC"
        );
    }

    #[test]
    fn draft_today_starts_at_the_next_hour_after_the_given_instant() {
        let zone = TimeZone::get("Asia/Tokyo").unwrap();
        let now = utc(2026, 10, 31, 23, 20, 0);
        let today = now.to_zoned_datetime(zone.clone()).date();
        let EventTimeInput::Timed { start, .. } =
            EventDraft::new_in(&zone, now, "work".into(), today).time
        else {
            panic!("a new draft is timed");
        };
        assert_eq!(start, utc(2026, 11, 1, 0, 0, 0));
    }

    #[test]
    fn draft_start_on_another_day_is_nine_oclock_also_on_dst_days() {
        let time_zone = berlin();
        let now = zoned(&time_zone, date(2026, 3, 20).at(14, 5, 0, 0));
        for (month, day, utc_hour) in [(3, 29, 7), (10, 25, 8)] {
            let date = date(2026, month, day);
            let start = draft_start(&time_zone, &now, date);
            assert_eq!(
                start.timestamp(),
                utc(2026, month, day, utc_hour, 0, 0),
                "{date}"
            );
        }
    }

    #[test]
    fn draft_start_in_the_spring_gap_rounds_to_the_first_valid_hour() {
        let time_zone = berlin();
        // 01:30 CET is 00:30 UTC. One hour later is 03:30 CEST, because 02:00..03:00 is missing.
        let now = zoned(&time_zone, date(2026, 3, 29).at(1, 30, 0, 0));
        let start = draft_start(&time_zone, &now, now.date());
        assert_eq!(start.timestamp(), utc(2026, 3, 29, 1, 0, 0));
        assert!(start > now);
    }

    #[test]
    fn draft_start_in_the_repeated_autumn_hour_falls_back_to_one_hour_from_now() {
        let time_zone = berlin();
        // 01:30 CEST is 23:30 UTC. One hour later is 02:30 CEST, and 02:00 occurs twice.
        let now = "2026-10-24T23:30:00Z"
            .parse::<Timestamp>()
            .unwrap()
            .to_zoned_datetime(time_zone.clone());
        let start = draft_start(&time_zone, &now, now.date());
        assert_eq!(start, &now + SignedDuration::from_hours(1));
    }
}
