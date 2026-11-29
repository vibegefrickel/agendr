use super::{DiagnosticDay, ProviderRange, day_range_in};
use agendr::model::local_time;
use agendr::{
    app::Clock,
    backend::{CalendarBackend, MockBackend},
    model::{
        AuthorizationStatus, CalendarInfo, Event as CalendarEvent, FetchRequest, InstantRange,
    },
};
use jiff::{Timestamp, tz::TimeZone};
use jiff::{
    ToSpan as _,
    civil::{Date, date},
};

mod day_range;
mod event_line;
mod failures;
mod local;
mod provider;

async fn diagnostic_cache() -> (
    tempfile::TempDir,
    agendr::cache::Cache,
    Vec<CalendarEvent>,
    Vec<CalendarInfo>,
    Clock,
    Date,
) {
    let zone = &berlin();
    let date = date(2026, 9, 10);
    let instant = local_time::resolve(zone, date.at(10, 0, 0, 0))
        .single()
        .unwrap();
    let clock = Clock::Fixed(instant.clone());
    let backend = MockBackend::seeded_at_in(zone, date);
    let calendars = backend.calendars().await.unwrap();
    let start = utc(2026, 9, 1, 0, 0, 0);
    let end = utc(2026, 9, 30, 0, 0, 0);
    let request = FetchRequest {
        instant_range: InstantRange { start, end },
        all_day_range: None,
    };
    let events = backend.fetch_events(request, &[]).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cache = agendr::cache::Cache::open(dir.path().join("cache.sqlite3")).unwrap();
    cache.save_calendars(&calendars).unwrap();
    cache.replace_events(start, end, &events).unwrap();
    cache
        .save_authorization(AuthorizationStatus::FullAccess)
        .unwrap();
    (dir, cache, events, calendars, clock, date)
}

/// Gives the diagnosed day and a provider range of that one day.
fn day_and_provider(clock: Clock, date: Date) -> (DiagnosticDay, ProviderRange) {
    let (start, end) = day_range_in(&clock.zone(), date).unwrap();
    let next_date = date.tomorrow().unwrap();
    let day = DiagnosticDay {
        clock,
        date,
        next_date,
        start,
        end,
    };
    let provider = ProviderRange {
        start_date: date,
        end_date: next_date,
        start,
        end,
    };
    (day, provider)
}

/// Gives a provider range of three days from `date`, wider than the diagnosed day.
fn three_day_provider(clock: &Clock, date: Date) -> ProviderRange {
    let end_date = date + 3.days();
    let zone = clock.zone();
    ProviderRange {
        start_date: date,
        end_date,
        start: day_range_in(&zone, date).unwrap().0,
        end: day_range_in(&zone, end_date).unwrap().0,
    }
}

/// Gives the event IDs of the event lines below `header`, in the order of the report.
fn event_ids_below<'text>(text: &'text str, header: &str) -> Vec<&'text str> {
    text.lines()
        .skip_while(|line| *line != header)
        .skip(1)
        .map_while(|line| line.strip_prefix("  id="))
        .filter_map(|line| line.split(" | ").next())
        .collect()
}

/// The mock events that touch 2026-09-10 in Berlin, sorted by ID.
const EVENTS_ON_THE_DAY: [&str; 6] = [
    "mock-all-day-multi",
    "mock-all-day-one",
    "mock-all-day-shifted",
    "mock-gym",
    "mock-review",
    "mock-standup",
];

fn sorted(mut ids: Vec<&str>) -> Vec<&str> {
    ids.sort_unstable();
    ids
}

/// Gives the zone of the fixed clock of the tests.
fn berlin() -> TimeZone {
    TimeZone::get("Europe/Berlin").unwrap()
}

/// Gives a zone with a DST gap at midnight, so that a day can start at 01:00.
fn santiago() -> TimeZone {
    TimeZone::get("America/Santiago").unwrap()
}

/// Gives the instant of a UTC date and time.
fn utc(year: i16, month: i8, day: i8, hour: i8, minute: i8, second: i8) -> Timestamp {
    date(year, month, day)
        .at(hour, minute, second, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
        .timestamp()
}
