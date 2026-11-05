use super::{DiagnosticDay, ProviderRange, day_range_in};
use agendr::{
    app::Clock,
    backend::{CalendarBackend, MockBackend},
    model::{AuthorizationStatus, CalendarInfo, Event as CalendarEvent},
};
use chrono::{Duration, NaiveDate, TimeZone, Utc};
use chrono_tz::Europe::Berlin;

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
    NaiveDate,
) {
    let zone = &Berlin;
    let date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    let instant = zone
        .from_local_datetime(&date.and_hms_opt(10, 0, 0).unwrap())
        .single()
        .unwrap();
    let clock = Clock::Fixed(instant);
    let backend = MockBackend::seeded_at_in(zone, date);
    let calendars = backend.calendars().await.unwrap();
    let start = Utc.with_ymd_and_hms(2026, 9, 1, 0, 0, 0).unwrap();
    let end = Utc.with_ymd_and_hms(2026, 9, 30, 0, 0, 0).unwrap();
    let events = backend.events(start, end, &[]).await.unwrap();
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
fn day_and_provider(clock: Clock, date: NaiveDate) -> (DiagnosticDay, ProviderRange) {
    let (start, end) = day_range_in(&clock.zone(), date).unwrap();
    let next_date = date.succ_opt().unwrap();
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
fn three_day_provider(clock: Clock, date: NaiveDate) -> ProviderRange {
    let end_date = date + Duration::days(3);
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
