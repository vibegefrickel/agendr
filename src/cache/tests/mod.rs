use crate::model::local_time;
use jiff::civil::Date;
mod calendars;
mod coverage;
mod maintenance;
mod opening;
mod search;
mod snapshots;

use super::recovery::{free_path, is_sqlite_corruption};
use super::schema::CACHE_SCHEMA_VERSION;
use super::*;
use crate::model::{
    AuthorizationStatus, Availability, CalendarInfo, Event, InvitationStatus, RecurrenceFrequency,
    RecurrenceRule, TimeZoneProvenance,
};
use jiff::tz::TimeZone;

fn event(title: &str) -> Event {
    Event {
        id: "event-1".into(),
        provider_id: Some("event-1".into()),
        series_id: None,
        calendar_id: "cal-1".into(),
        title: title.into(),
        start: "2026-08-21T09:00:00Z".parse().unwrap(),
        end: "2026-08-21T10:00:00Z".parse().unwrap(),
        all_day: false,
        all_day_start_date: None,
        all_day_end_date_exclusive: None,
        location: "Berlin".into(),
        notes: "migration plan".into(),
        url: String::new(),
        time_zone: "Europe/Berlin".into(),
        time_zone_provenance: TimeZoneProvenance::Unknown,
        availability: Availability::Busy,
        organizer: None,
        attendees: vec![],
        alarms: vec![],
        recurrence: vec![],
        has_recurrence: false,
        is_detached: false,
        invitation_status: InvitationStatus::Unknown,
    }
}

/// Opens a new cache in a temporary directory. The directory lives as long as the returned guard.
fn temporary_cache() -> (tempfile::TempDir, Cache) {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    (dir, cache)
}

/// Gives the UTC bounds of one local calendar day in `time_zone`.
fn local_day(time_zone: &TimeZone, date: Date) -> (Timestamp, Timestamp) {
    let midnight = |day: Date| {
        local_time::start_of_day(time_zone, day)
            .unwrap()
            .timestamp()
    };
    (midnight(date), midnight(date.tomorrow().unwrap()))
}

/// Builds an event with its own ID between two UTC instants.
fn event_between(id: &str, title: &str, start: Timestamp, end: Timestamp) -> Event {
    Event {
        id: id.into(),
        start,
        end,
        ..event(title)
    }
}

/// Builds a writable local calendar with `id` and `title`.
fn calendar_titled(id: &str, title: &str) -> CalendarInfo {
    CalendarInfo {
        id: id.into(),
        source_id: "source-1".into(),
        permissions: crate::model::CalendarPermissions::default(),
        title: title.into(),
        account: String::new(),
        provider: "Local".into(),
        color: "#fff".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    }
}
