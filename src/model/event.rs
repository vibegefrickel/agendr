use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use serde::{Deserialize, Serialize};

use super::{Alarm, CalendarInfo, RecurrenceRule};

/// An attendee or the organizer of an event.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Attendee {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub email: String,
    #[serde(default)]
    pub status: InvitationStatus,
    #[serde(default)]
    pub is_current_user: bool,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub participant_type: String,
    #[serde(default)]
    pub schedule_status: String,
}

/// The reply of an attendee to an invitation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum InvitationStatus {
    Accepted,
    Declined,
    Tentative,
    Pending,
    Delegated,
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
    #[default]
    Busy,
    Free,
    Tentative,
    Unavailable,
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
    pub calendar_id: String,
    pub title: String,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    #[serde(default)]
    pub all_day: bool,
    /// The calendar dates of an all-day event, as the helper normalizes them. They are optional,
    /// so that older cached payloads stay readable. Never compute a missing value from the UTC
    /// instants: the helper can interpret a floating date in another time zone.
    #[serde(default)]
    pub all_day_start_date: Option<NaiveDate>,
    #[serde(default)]
    pub all_day_end_date_exclusive: Option<NaiveDate>,
    #[serde(default)]
    pub location: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub time_zone: String,
    #[serde(default)]
    pub time_zone_provenance: TimeZoneProvenance,
    #[serde(default)]
    pub availability: Availability,
    #[serde(default)]
    pub organizer: Option<Attendee>,
    #[serde(default)]
    pub attendees: Vec<Attendee>,
    #[serde(default)]
    pub alarms: Vec<Alarm>,
    #[serde(default)]
    pub recurrence: Vec<RecurrenceRule>,
    #[serde(default)]
    pub has_recurrence: bool,
    #[serde(default)]
    pub is_detached: bool,
    #[serde(default)]
    pub invitation_status: InvitationStatus,
}

/// The source of `Event::time_zone`. A floating event has only the fallback zone of the helper.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum TimeZoneProvenance {
    ExplicitEvent,
    HelperFallback,
    #[default]
    Unknown,
}

impl Event {
    /// Gives the title for the screen. The helper sends the real title, also an empty one, so
    /// that a save does not write a placeholder into the calendar.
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
    /// zone, and an empty zone keeps it floating on save, also after the machine zone changed.
    pub fn draft_time_zone(&self) -> String {
        if self.time_zone_provenance == TimeZoneProvenance::HelperFallback {
            String::new()
        } else {
            self.time_zone.clone()
        }
    }

    /// Gives the all-day dates only if the payload holds a valid date range. It never falls back
    /// to `start` and `end`, because these instants lose the floating date of `EventKit`.
    pub fn all_day_date_range(&self) -> Option<(NaiveDate, NaiveDate)> {
        let (start, end) = (self.all_day_start_date?, self.all_day_end_date_exclusive?);
        (self.all_day && end > start).then_some((start, end))
    }

    /// Tells if the all-day dates overlap the half-open date interval. Without valid all-day
    /// dates the answer is `false`, and the caller uses the instants.
    pub fn all_day_intersects_dates(&self, start: NaiveDate, end_exclusive: NaiveDate) -> bool {
        self.all_day_date_range()
            .is_some_and(|(event_start, event_end)| {
                event_start < end_exclusive && event_end > start
            })
    }

    /// Gives the start date in `zone` for read-only grouping and details, so that tests and a
    /// fixed clock do not depend on the machine. Valid all-day dates never go through `zone` or
    /// `time_zone`.
    pub fn display_start_date_in<Tz: TimeZone>(&self, zone: &Tz) -> NaiveDate {
        self.all_day_date_range().map_or_else(
            || self.start.with_timezone(zone).date_naive(),
            |(start, _)| start,
        )
    }

    /// Gives the first and the last local date on which the event shows. Both dates are inclusive.
    pub fn date_span_in<Tz: TimeZone>(&self, zone: &Tz) -> (NaiveDate, NaiveDate) {
        if let Some((start, end_exclusive)) = self.all_day_date_range() {
            return (start, end_exclusive - Duration::days(1));
        }
        // Timed events and old all-day payloads without dates use the instants.
        let local_start = self.start.with_timezone(zone).date_naive();
        let local_end = self.end.with_timezone(zone);
        // An event that ends at 00:00 does not show on the day that starts there.
        // A zero-length event at 00:00 shows on its day.
        let last_date = if self.end > self.start && local_end.time() == NaiveTime::MIN {
            local_end.date_naive() - Duration::days(1)
        } else {
            local_end.date_naive()
        };
        (local_start, last_date)
    }

    /// Tells if the event shows on `date` in `zone`. The end of the event is exclusive.
    pub fn occurs_on_in<Tz: TimeZone>(&self, zone: &Tz, date: NaiveDate) -> bool {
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
            calendar
                .map(|calendar| calendar.title.as_str())
                .unwrap_or_default()
        )
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
    }
}

/// The reply that the user sends to an invitation.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum InvitationResponse {
    Accept,
    Decline,
    Maybe,
}

#[cfg(test)]
mod tests;
