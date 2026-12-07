use super::berlin;
use super::{
    EVENTS_ON_THE_DAY, day_and_provider, diagnostic_cache, event_ids_below, sorted,
    three_day_provider,
};
use crate::cli::debug_events::provider_layers::{
    print_provider_identities, print_provider_layers, refresh_provider_range,
};
use agendr::backend::{MockBackend, OfflineBackend};
use agendr::model::duplicate_occurrence_ids;
use jiff::SignedDuration;
use std::sync::Arc;

#[tokio::test]
async fn duplicate_occurrence_ids_groups_same_id_with_different_times() {
    let (_dir, _cache, events, _calendars, _clock, _date) = diagnostic_cache().await;
    let template = events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap();
    let first = template.clone();
    let mut second = template.clone();
    second.start = first.start + SignedDuration::from_hours(1);
    second.end = second.start + SignedDuration::from_hours(1);

    let occurrences = [first, second];
    let duplicates = duplicate_occurrence_ids(&occurrences);
    assert_eq!(duplicates.len(), 1);
    assert_eq!(duplicates.values().next().unwrap().len(), 2);
}

#[tokio::test]
async fn duplicate_occurrence_ids_ignores_repeated_identical_occurrences() {
    let (_dir, _cache, events, _calendars, _clock, _date) = diagnostic_cache().await;
    let review = events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap();
    let occurrences = [review.clone(), review.clone()];
    assert!(duplicate_occurrence_ids(&occurrences).is_empty());
}

#[tokio::test]
async fn print_provider_layers_reports_mock_backend_events() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, _) = day_and_provider(clock.clone(), date);
    let provider = three_day_provider(&clock, date);
    let backend = MockBackend::seeded_at_in(&berlin(), date);
    let mut out = Vec::new();
    assert!(
        print_provider_layers(&mut out, &backend, &day, provider)
            .await
            .unwrap()
    );
    let text = String::from_utf8(out).unwrap();

    let expected = "
EventKit authorization          FullAccess

EventKit response              8 events in [2026-09-10 , 2026-09-13)
EventKit unique IDs            8
EventKit duplicate occurrence IDs none

EventKit events touching 2026-09-10:
";
    assert!(text.starts_with(expected), "{text}");
    assert_eq!(
        sorted(event_ids_below(
            &text,
            "EventKit events touching 2026-09-10:"
        )),
        EVENTS_ON_THE_DAY
    );
}

#[tokio::test]
async fn print_provider_layers_stops_when_the_provider_is_unavailable() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, provider) = day_and_provider(clock, date);
    let backend = OfflineBackend::new("no helper");
    let mut out = Vec::new();
    assert!(
        !print_provider_layers(&mut out, &backend, &day, provider)
            .await
            .unwrap()
    );
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "
EventKit authorization          unavailable (calendar service is unavailable: no helper)
EventKit response              unavailable (calendar service is unavailable: no helper)
"
    );
}

#[tokio::test]
async fn print_provider_identities_lists_duplicate_occurrences() {
    let (_dir, _cache, events, _calendars, clock, date) = diagnostic_cache().await;
    let (_, provider) = day_and_provider(clock, date);
    let template = events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap();
    let mut moved = template.clone();
    moved.start = template.start + SignedDuration::from_hours(1);
    moved.end = moved.start + SignedDuration::from_hours(1);
    moved.title = "Moved\nreview".into();
    let gym = events.iter().find(|event| event.id == "mock-gym").unwrap();

    let mut out = Vec::new();
    print_provider_identities(&mut out, &[template.clone(), gym.clone(), moved], provider).unwrap();

    assert_eq!(
        String::from_utf8(out).unwrap(),
        "
EventKit response              3 events in [2026-09-10 , 2026-09-11)
EventKit unique IDs            2
EventKit duplicate occurrence identities:
  id=mock-review:
    start=2026-09-10T11:00:00+00:00 end=2026-09-10T12:00:00+00:00 provider_id=mock-review series_id=unavailable calendar=work title=Architecture review
    start=2026-09-10T12:00:00+00:00 end=2026-09-10T13:00:00+00:00 provider_id=mock-review series_id=unavailable calendar=work title=Moved review
"
    );
}

#[tokio::test]
async fn print_provider_identities_reports_no_duplicates() {
    let (_dir, _cache, events, _calendars, clock, date) = diagnostic_cache().await;
    let (_, provider) = day_and_provider(clock, date);
    let mut out = Vec::new();
    print_provider_identities(&mut out, &events[..2], provider).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "
EventKit response              2 events in [2026-09-10 , 2026-09-11)
EventKit unique IDs            2
EventKit duplicate occurrence IDs none
"
    );
}

#[tokio::test]
async fn refresh_provider_range_fills_an_empty_cache() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let dir = tempfile::tempdir().unwrap();
    let cache = agendr::cache::Cache::open(dir.path().join("cache.sqlite3")).unwrap();
    let (day, _) = day_and_provider(clock.clone(), date);
    let provider = three_day_provider(&clock, date);
    let rows = || {
        cache
            .events_intersecting_diagnostic_day(day.start, day.end, day.date, day.next_date)
            .unwrap()
    };
    assert!(rows().is_empty());

    let backend = Arc::new(MockBackend::seeded_at_in(&berlin(), date));
    let mut out = Vec::new();
    refresh_provider_range(&mut out, backend, &cache, &day, provider)
        .await
        .unwrap();

    assert_eq!(
        String::from_utf8(out).unwrap(),
        "
Authoritative cache refresh     completed for [2026-09-10 , 2026-09-13)
Cache rows after refresh        6
Snapshot events after refresh   6
"
    );
    let cached = rows();
    assert_eq!(
        sorted(cached.iter().map(|event| event.id.as_str()).collect()),
        EVENTS_ON_THE_DAY
    );
}
