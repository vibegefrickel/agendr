use super::{instant, local_time};
use jiff::{Timestamp, ToSpan as _, civil::Date, tz::TimeZone};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

use super::{Alarm, CalendarInfo, RecurrenceRule};

/// An attendee or the organizer of an event.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Attendee {
    /// The display name of the person.
    #[serde(default)]
    pub name: String,
    /// The email address of the person.
    #[serde(default)]
    pub email: String,
    /// The reply of the person to the invitation.
    #[serde(default)]
    pub status: InvitationStatus,
    /// Is true if this person is the user.
    #[serde(default)]
    pub is_current_user: bool,
    /// `required`, `optional`, `chair`, `nonParticipant` or `unknown`. The details show it.
    #[serde(default)]
    pub role: String,
    /// `person`, `room`, `resource`, `group` or `unknown`. The details show it.
    #[serde(default)]
    pub participant_type: String,
    /// The delivery status of the invitation. The helper always sends `unavailable`.
    #[serde(default)]
    pub schedule_status: String,
}

/// The reply of an attendee to an invitation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum InvitationStatus {
    /// The attendee accepted the invitation.
    Accepted,
    /// The attendee declined the invitation.
    Declined,
    /// The attendee answered with maybe.
    Tentative,
    /// The attendee did not answer yet.
    Pending,
    /// The attendee passed the invitation to another person.
    Delegated,
    /// The reply is not known.
    #[default]
    Unknown,
}

impl std::fmt::Display for InvitationStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                Self::Accepted => "accepted",
                Self::Declined => "declined",
                Self::Tentative => "maybe",
                Self::Pending => "pending",
                Self::Delegated => "delegated",
                Self::Unknown => "unknown",
            }
        )
    }
}

/// How the event shows in free-busy views.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum Availability {
    /// The event blocks the time.
    #[default]
    Busy,
    /// The event leaves the time free.
    Free,
    /// The event blocks the time, but the attendee is not sure.
    Tentative,
    /// The attendee is not available.
    Unavailable,
    /// The calendar does not support the availability.
    NotSupported,
}

impl std::fmt::Display for Availability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}",
            match self {
                Self::Busy => "busy",
                Self::Free => "free",
                Self::Tentative => "tentative",
                Self::Unavailable => "unavailable",
                Self::NotSupported => "not supported",
            }
        )
    }
}

/// One concrete event or occurrence as the helper reports it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Event {
    /// The identity of this occurrence in the app and in the cache. It is equal to the provider
    /// lookup identifier. `provider_id` and `series_id` show where the two differ.
    pub id: String,
    /// The identifier that the `EventKit` mutation requests accept. It is optional, so that older
    /// cached payloads without it stay readable.
    #[serde(default)]
    pub provider_id: Option<String>,
    /// The `EventKit` calendar item or series identifier, if `EventKit` gives one. It is
    /// metadata only and never a cache key alone.
    #[serde(default)]
    pub series_id: Option<String>,
    /// The id of the calendar that holds the event.
    pub calendar_id: String,
    /// The title as the user wrote it. It can be empty.
    pub title: String,
    /// The start in UTC.
    #[serde(with = "instant::serde_wire")]
    pub start: Timestamp,
    /// The end in UTC. The end is exclusive.
    #[serde(with = "instant::serde_wire")]
    pub end: Timestamp,
    /// Is true if the event lasts whole days.
    #[serde(default)]
    pub all_day: bool,
    /// The calendar dates of an all-day event, as the helper normalizes them. They are optional,
    /// so that older cached payloads stay readable. Never compute a missing value from the UTC
    /// instants: the helper can interpret a floating date in another time zone.
    #[serde(default)]
    pub all_day_start_date: Option<Date>,
    /// The day after the last day of an all-day event, without a time zone.
    #[serde(default)]
    pub all_day_end_date_exclusive: Option<Date>,
    /// The location text. It can have several lines.
    #[serde(default)]
    pub location: String,
    /// The notes text.
    #[serde(default)]
    pub notes: String,
    /// The URL of the event. It is empty if the event has none.
    #[serde(default)]
    pub url: String,
    /// The IANA name of the time zone of the event. It is empty for a floating event.
    #[serde(default)]
    pub time_zone: String,
    /// The source of `time_zone`.
    #[serde(default)]
    pub time_zone_provenance: TimeZoneProvenance,
    /// How the event shows in free-busy views.
    #[serde(default)]
    pub availability: Availability,
    /// The organizer of the event, if the provider gives one.
    #[serde(default)]
    pub organizer: Option<Attendee>,
    /// The attendees without the organizer.
    #[serde(default)]
    pub attendees: Vec<Attendee>,
    /// The alarms of the event.
    #[serde(default)]
    pub alarms: Vec<Alarm>,
    /// The recurrence rules of the event.
    #[serde(default)]
    pub recurrence: Vec<RecurrenceRule>,
    /// Is true if the event belongs to a series.
    #[serde(default)]
    pub has_recurrence: bool,
    /// Is true if the occurrence changed and no longer follows its series.
    #[serde(default)]
    pub is_detached: bool,
    /// The reply of the user to the invitation.
    #[serde(default)]
    pub invitation_status: InvitationStatus,
}

/// The source of `Event::time_zone`. A floating event has only the fallback zone of the helper.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum TimeZoneProvenance {
    /// The event has its own time zone.
    ExplicitEvent,
    /// The helper used its own zone, because the event is floating.
    HelperFallback,
    /// The source of the zone is not known.
    #[default]
    Unknown,
}

impl Event {
    /// Gives the title for the screen. The helper sends the real title, also an empty one.
    /// Thus a save writes no placeholder into the calendar.
    pub fn display_title(&self) -> &str {
        if self.title.trim().is_empty() {
            "(Untitled)"
        } else {
            &self.title
        }
    }

    /// Gives the lines of the location without blank lines. A provider writes an address with a
    /// line break between the street and the city.
    pub fn location_lines(&self) -> impl Iterator<Item = &str> {
        self.location
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
    }

    /// Gives the zone for a draft of this event. A floating event has only the helper fallback
    /// zone. An empty zone keeps it floating on save, also after the machine zone changed.
    pub fn draft_time_zone(&self) -> String {
        if self.time_zone_provenance == TimeZoneProvenance::HelperFallback {
            String::new()
        } else {
            self.time_zone.clone()
        }
    }

    /// Gives the all-day dates only if the payload holds a valid date range. It never falls back
    /// to `start` and `end`, because these instants lose the floating date of `EventKit`.
    pub fn all_day_date_range(&self) -> Option<(Date, Date)> {
        let (start, end) = (self.all_day_start_date?, self.all_day_end_date_exclusive?);
        (self.all_day && end > start).then_some((start, end))
    }

    /// Tells if the all-day dates overlap the half-open date interval. Without valid all-day
    /// dates the answer is `false`, and the caller uses the instants.
    pub fn all_day_intersects_dates(&self, start: Date, end_exclusive: Date) -> bool {
        self.all_day_date_range()
            .is_some_and(|(event_start, event_end)| {
                event_start < end_exclusive && event_end > start
            })
    }

    /// Tells if the instants overlap `[start, end)`. A zero-length event at `start` belongs to
    /// the interval, so that every view and the debug report show it on the same day.
    pub fn instants_intersect(&self, start: Timestamp, end: Timestamp) -> bool {
        self.start < end && (self.end > start || self.start >= start)
    }

    /// Gives the start date in `zone` for read-only grouping, so that no test depends on the
    /// machine. Valid all-day dates never go through `zone` or `time_zone`.
    pub fn display_start_date_in(&self, zone: &TimeZone) -> Date {
        self.all_day_date_range().map_or_else(
            || self.start.to_zoned_datetime(zone.clone()).date(),
            |(start, _)| start,
        )
    }

    /// Gives the first and the last local date on which the event shows. Both dates are inclusive.
    pub fn date_span_in(&self, zone: &TimeZone) -> (Date, Date) {
        if let Some((start, end_exclusive)) = self.all_day_date_range() {
            return (start, end_exclusive - 1.day());
        }
        // Timed events and old all-day payloads without dates use the instants.
        let local_start = self.start.to_zoned_datetime(zone.clone()).date();
        (
            local_start,
            local_time::end_date(zone, self.start, self.end),
        )
    }

    /// Tells if the event shows on `date` in `zone`. The end of the event is exclusive.
    pub fn occurs_on_in(&self, zone: &TimeZone, date: Date) -> bool {
        let (first, last) = self.date_span_in(zone);
        first <= date && date <= last
    }

    /// Gives the lowercase text that the search matches, with single spaces between the words.
    /// The cache stores the text without a calendar and adds the calendar title at query time.
    pub fn searchable_text(&self, calendar: Option<&CalendarInfo>) -> String {
        let attendees = self
            .attendees
            .iter()
            .map(|attendee| format!("{} {}", attendee.name, attendee.email))
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            "{} {} {} {} {}",
            self.title,
            self.notes,
            self.location,
            attendees,
            calendar.map_or_default(|calendar| calendar.title.as_str())
        )
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
    }
}

/// Groups the events by an ID that occurs with different instants.
///
/// The cache keeps one row for each ID, so such an ID loses occurrences. Repeats with equal
/// instants overwrite each other with the same row and lose nothing.
pub fn duplicate_occurrence_ids(events: &[Event]) -> BTreeMap<&str, Vec<&Event>> {
    let mut occurrences = BTreeMap::<&str, Vec<&Event>>::new();
    for event in events {
        occurrences.entry(&event.id).or_default().push(event);
    }
    occurrences.retain(|_, events| {
        events
            .windows(2)
            .any(|pair| pair[0].start != pair[1].start || pair[0].end != pair[1].end)
    });
    occurrences
}

#[cfg(test)]
mod tests;
