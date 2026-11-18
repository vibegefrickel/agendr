//! The demo calendars, sources and events of `--mock` and the tests.

use crate::model::{
    Alarm, Availability, CalendarInfo, CalendarPermissions, CalendarSource, Event,
    InvitationStatus, RecurrenceFrequency, RecurrenceRule, TimeZoneProvenance, weekday_code,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};

/// The fixed date of the all-day fixtures.
// Const evaluation rejects an invalid date at build time.
const SEP_10: NaiveDate = NaiveDate::from_ymd_opt(2026, 9, 10).expect("valid fixture date");

/// The seeded events: timed events around `today` and all-day events at a fixed date.
pub(super) fn seed_events<Zone: TimeZone>(zone: &Zone, today: NaiveDate) -> Vec<Event> {
    let timed = |id: &str, calendar: &str, title: &str, day: i64, hour: u32, minutes: i64| {
        let date = today + Duration::days(day);
        let naive = date.and_time(NaiveTime::from_hms_opt(hour, 0, 0).unwrap_or_default());
        timed_event(id, calendar, title, fixture_start(zone, naive), minutes)
    };
    let mut events = vec![
        weekly_standup(
            timed("mock-standup", "work", "Team stand-up", 0, 9, 30),
            today,
        ),
        timed("mock-review", "work", "Architecture review", 0, 13, 60),
        timed("mock-gym", "personal", "Gym", 0, 18, 90),
        timed("mock-planning", "work", "Project planning", 1, 10, 60),
        timed("mock-dinner", "personal", "Dinner with friends", 2, 19, 120),
    ];
    events.extend(all_day_events());
    events
}

/// Adds the alarm, the location and the weekly rule that the form tests read.
fn weekly_standup(mut standup: Event, today: NaiveDate) -> Event {
    standup.location = "Video call".into();
    standup.alarms = vec![Alarm {
        relative_seconds: Some(-900),
        absolute_date: None,
        is_editable: true,
    }];
    standup.recurrence = vec![RecurrenceRule {
        frequency: RecurrenceFrequency::Weekly,
        interval: 1,
        days_of_week: vec![weekday_code(today.weekday()).to_owned()],
        occurrence_count: None,
        end_date: None,
    }];
    standup.has_recurrence = true;
    standup
}

/// The all-day fixtures: one day, several days, legacy dates and shifted instants.
fn all_day_events() -> Vec<Event> {
    let mut shifted_all_day = all_day_event(
        "mock-all-day-shifted",
        "Timezone-shifted all-day fixture",
        SEP_10,
        SEP_10 + Duration::days(1),
        true,
    );
    // The instants contradict the trusted dates. Thus the dates, not the instants, must decide
    // the fetch and the view membership of all-day events.
    shifted_all_day.start = (SEP_10 - Duration::days(1))
        .and_time(NaiveTime::MIN)
        .and_utc();
    shifted_all_day.end = SEP_10.and_time(NaiveTime::MIN).and_utc();
    vec![
        all_day_event(
            "mock-all-day-one",
            "All-day fixture",
            SEP_10,
            SEP_10 + Duration::days(1),
            true,
        ),
        all_day_event(
            "mock-all-day-multi",
            "Multi-day fixture",
            SEP_10,
            SEP_10 + Duration::days(3),
            true,
        ),
        all_day_event(
            "mock-all-day-legacy",
            "Legacy all-day fixture",
            SEP_10 + Duration::days(5),
            SEP_10 + Duration::days(6),
            false,
        ),
        shifted_all_day,
    ]
}

/// A timed event in the machine zone without alarms, attendees or recurrence.
fn timed_event(id: &str, calendar: &str, title: &str, start: DateTime<Utc>, minutes: i64) -> Event {
    Event {
        id: id.into(),
        provider_id: Some(id.into()),
        series_id: None,
        calendar_id: calendar.into(),
        title: title.into(),
        start,
        end: start + Duration::minutes(minutes),
        all_day: false,
        all_day_start_date: None,
        all_day_end_date_exclusive: None,
        location: String::new(),
        notes: String::new(),
        url: String::new(),
        time_zone: iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into()),
        time_zone_provenance: TimeZoneProvenance::ExplicitEvent,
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

/// A personal all-day event. Without `trusted_dates`, it models a legacy event with no date range.
fn all_day_event(
    id: &str,
    title: &str,
    start: NaiveDate,
    end_exclusive: NaiveDate,
    trusted_dates: bool,
) -> Event {
    Event {
        id: id.into(),
        provider_id: Some(id.into()),
        series_id: None,
        calendar_id: "personal".into(),
        title: title.into(),
        start: start.and_time(NaiveTime::MIN).and_utc(),
        end: end_exclusive.and_time(NaiveTime::MIN).and_utc(),
        all_day: true,
        all_day_start_date: trusted_dates.then_some(start),
        all_day_end_date_exclusive: trusted_dates.then_some(end_exclusive),
        location: String::new(),
        notes: String::new(),
        url: String::new(),
        time_zone: "Europe/Berlin".into(),
        time_zone_provenance: TimeZoneProvenance::ExplicitEvent,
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

/// Takes the time zone as a parameter, so tests can use a DST gap or overlap.
pub(super) fn fixture_start<Zone: TimeZone>(zone: &Zone, naive: NaiveDateTime) -> DateTime<Utc> {
    // The fixture hours avoid DST changes. A skipped or doubled local time falls back to UTC.
    zone.from_local_datetime(&naive)
        .single()
        .map_or_else(|| naive.and_utc(), |local| local.with_timezone(&Utc))
}

/// The seeded calendars: writable, read-only and metadata-locked fixtures.
pub(super) fn seed_calendars() -> Vec<CalendarInfo> {
    vec![
        CalendarInfo {
            id: "work".into(),
            source_id: "mock-work".into(),
            permissions: CalendarPermissions {
                can_create_events: true,
                can_modify_events: true,
                can_modify_metadata: true,
                can_delete: true,
            },
            title: "Work".into(),
            account: "Google Workspace".into(),
            provider: "CalDAV".into(),
            color: "#4C8DFF".into(),
            is_writable: true,
            enabled: true,
            is_default: true,
        },
        CalendarInfo {
            id: "personal".into(),
            source_id: "mock-personal".into(),
            permissions: CalendarPermissions {
                can_create_events: true,
                can_modify_events: true,
                can_modify_metadata: true,
                can_delete: true,
            },
            title: "Personal".into(),
            account: "iCloud".into(),
            provider: "iCloud".into(),
            color: "#35C759".into(),
            is_writable: true,
            enabled: true,
            is_default: false,
        },
        CalendarInfo {
            id: "holidays".into(),
            source_id: "mock-subscribed".into(),
            permissions: CalendarPermissions::default(),
            title: "Holidays".into(),
            account: "Subscriptions".into(),
            provider: "Subscribed".into(),
            color: "#FF3B30".into(),
            is_writable: false,
            enabled: true,
            is_default: false,
        },
        CalendarInfo {
            id: "calendar-delete-test".into(),
            source_id: "mock-local".into(),
            permissions: CalendarPermissions {
                can_create_events: true,
                can_modify_events: true,
                can_modify_metadata: true,
                can_delete: true,
            },
            title: "Delete Test".into(),
            account: "On My Mac".into(),
            provider: "Local".into(),
            color: "#8E8E93".into(),
            is_writable: true,
            enabled: true,
            is_default: false,
        },
        CalendarInfo {
            id: "shared".into(),
            source_id: "mock-exchange".into(),
            permissions: CalendarPermissions {
                can_create_events: true,
                can_modify_events: true,
                can_modify_metadata: false,
                can_delete: false,
            },
            title: "Shared Calendar".into(),
            account: "Team Exchange".into(),
            provider: "Exchange".into(),
            color: "#AF52DE".into(),
            is_writable: true,
            enabled: true,
            is_default: false,
        },
    ]
}

/// The accounts of the seeded calendars plus one account that refuses new calendars.
pub(super) fn seed_sources() -> Vec<CalendarSource> {
    vec![
        CalendarSource {
            id: "mock-work".into(),
            title: "Google Workspace".into(),
            source_type: "caldav".into(),
            is_writable: true,
        },
        CalendarSource {
            id: "mock-personal".into(),
            title: "iCloud".into(),
            source_type: "icloud".into(),
            is_writable: true,
        },
        CalendarSource {
            id: "mock-subscribed".into(),
            title: "Subscriptions".into(),
            source_type: "subscribed".into(),
            is_writable: false,
        },
        CalendarSource {
            id: "mock-local".into(),
            title: "On My Mac".into(),
            source_type: "local".into(),
            is_writable: true,
        },
        CalendarSource {
            id: "mock-exchange".into(),
            title: "Team Exchange".into(),
            source_type: "exchange".into(),
            is_writable: true,
        },
        CalendarSource {
            id: "mock-denied".into(),
            title: "Restricted Account".into(),
            source_type: "other".into(),
            is_writable: false,
        },
    ]
}
