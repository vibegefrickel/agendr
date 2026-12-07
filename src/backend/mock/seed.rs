//! The demo calendars, sources and events of `--mock` and the tests.

use crate::model::{
    Alarm, Availability, CalendarInfo, CalendarPermissions, CalendarSource, Event,
    InvitationStatus, RecurrenceFrequency, RecurrenceRule, TimeZoneProvenance, weekday_code,
};
use crate::model::{instant, local_time};
use jiff::{
    SignedDuration, Timestamp, ToSpan as _,
    civil::{Date, DateTime, Time, date},
    tz::TimeZone,
};

/// The fixed date of the all-day fixtures.
// Const evaluation rejects an invalid date at build time.
const SEP_10: Date = date(2026, 9, 10);

/// The seeded events: timed events around `today` and all-day events at a fixed date.
pub(super) fn seed_events(zone: &TimeZone, today: Date) -> Vec<Event> {
    let timed = |id: &str, calendar: &str, title: &str, day: i64, hour: i8, minutes: i64| {
        let date = today + day.days();
        let local = date.to_datetime(Time::new(hour, 0, 0, 0).unwrap_or_default());
        timed_event(id, calendar, title, fixture_start(zone, local), minutes)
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
fn weekly_standup(mut standup: Event, today: Date) -> Event {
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
        SEP_10 + 1.day(),
        true,
    );
    // The instants contradict the trusted dates. Thus the dates, not the instants, must decide
    // the fetch and the view membership of all-day events.
    shifted_all_day.start = instant::from_utc((SEP_10 - 1.day()).to_datetime(Time::midnight()));
    shifted_all_day.end = instant::from_utc(SEP_10.to_datetime(Time::midnight()));
    vec![
        all_day_event(
            "mock-all-day-one",
            "All-day fixture",
            SEP_10,
            SEP_10 + 1.day(),
            true,
        ),
        all_day_event(
            "mock-all-day-multi",
            "Multi-day fixture",
            SEP_10,
            SEP_10 + 3.days(),
            true,
        ),
        all_day_event(
            "mock-all-day-legacy",
            "Legacy all-day fixture",
            SEP_10 + 5.days(),
            SEP_10 + 6.days(),
            false,
        ),
        shifted_all_day,
    ]
}

/// A timed event in the machine zone without alarms, attendees or recurrence.
fn timed_event(id: &str, calendar: &str, title: &str, start: Timestamp, minutes: i64) -> Event {
    Event {
        id: id.into(),
        provider_id: Some(id.into()),
        series_id: None,
        calendar_id: calendar.into(),
        title: title.into(),
        start,
        end: start + SignedDuration::from_mins(minutes),
        all_day: false,
        all_day_start_date: None,
        all_day_end_date_exclusive: None,
        location: String::new(),
        notes: String::new(),
        url: String::new(),
        time_zone: local_time::zone_name(&TimeZone::system()),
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
    start: Date,
    end_exclusive: Date,
    trusted_dates: bool,
) -> Event {
    Event {
        id: id.into(),
        provider_id: Some(id.into()),
        series_id: None,
        calendar_id: "personal".into(),
        title: title.into(),
        start: instant::from_utc(start.to_datetime(Time::midnight())),
        end: instant::from_utc(end_exclusive.to_datetime(Time::midnight())),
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

/// Gives the instant of a fixture time in `zone`, so that a test can use a DST gap or overlap.
pub(super) fn fixture_start(zone: &TimeZone, local: DateTime) -> Timestamp {
    // The fixture hours avoid DST changes. A skipped or doubled local time falls back to UTC.
    local_time::resolve(zone, local)
        .single()
        .map_or_else(|| instant::from_utc(local), |local| local.timestamp())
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
