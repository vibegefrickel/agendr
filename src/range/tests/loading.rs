use super::*;
use crate::model::local_time;
use crate::test_time::berlin;
use jiff::civil::Date;
use jiff::civil::date;

#[tokio::test]
async fn ensure_range_records_coverage_for_the_requested_interval() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let backend = Arc::new(MockBackend::seeded());
    let loader = RangeLoader::new(backend, cache.clone());
    let request = RangeRequest {
        id: 1,
        start: "2030-01-01T00:00:00Z".parse().unwrap(),
        end: "2030-02-01T00:00:00Z".parse().unwrap(),
        all_day_range: None,
    };
    loader.ensure_range(request).await.unwrap();
    assert!(cache.range_is_fetched(request.start, request.end).unwrap());
    assert_eq!(cache.stats().unwrap().fetched_range_count, 1);
}

#[tokio::test]
async fn trusted_all_day_fixture_survives_fetch_and_cache_despite_shifted_instants() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let backend = Arc::new(MockBackend::seeded());
    let loader = RangeLoader::new(backend, cache.clone());
    let request = RangeRequest {
        id: 2,
        start: "2026-09-10T00:00:00Z".parse().unwrap(),
        end: "2026-09-11T00:00:00Z".parse().unwrap(),
        all_day_range: Some(CalendarDateRange {
            start_date: date(2026, 9, 10),
            end_date_exclusive: date(2026, 9, 11),
        }),
    };
    let (snapshot, _) = loader.ensure_range(request).await.unwrap().unwrap();
    let event = snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-all-day-shifted")
        .unwrap();
    assert_eq!(
        event.all_day_date_range(),
        Some((date(2026, 9, 10), date(2026, 9, 11),))
    );
    assert!(cache.range_is_fetched(request.start, request.end).unwrap());
}

#[tokio::test]
async fn authoritative_refresh_replaces_a_complete_but_stale_day_with_all_provider_events() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let backend = Arc::new(MockBackend::seeded());
    let request = RangeRequest {
        id: 3,
        start: "2026-08-27T00:00:00Z".parse().unwrap(),
        end: "2026-08-28T00:00:00Z".parse().unwrap(),
        all_day_range: Some(CalendarDateRange {
            start_date: date(2026, 8, 27),
            end_date_exclusive: date(2026, 8, 28),
        }),
    };
    let template = backend
        .events(
            Timestamp::now() - SignedDuration::from_hours(7 * 24),
            Timestamp::now() + SignedDuration::from_hours(7 * 24),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| !event.all_day)
        .unwrap();
    let provider_events = (0..8)
        .map(|index| {
            let mut event = template.clone();
            event.id = format!("refreshed-{index}");
            event.start = format!("2026-08-27T{:02}:00:00Z", 8 + index)
                .parse()
                .unwrap();
            event.end = format!("2026-08-27T{:02}:30:00Z", 8 + index)
                .parse()
                .unwrap();
            event
        })
        .collect::<Vec<_>>();
    cache
        .replace_events(request.start, request.end, &provider_events[..4])
        .unwrap();
    assert!(cache.range_is_fetched(request.start, request.end).unwrap());
    backend.set_events_for_test(provider_events);

    let (snapshot, _) = RangeLoader::new(backend, cache.clone())
        .refresh_range(request)
        .await
        .unwrap();
    assert_eq!(snapshot.events.len(), 8);
    assert_eq!(cache.load_snapshot().unwrap().events.len(), 8);
}

#[tokio::test]
async fn backend_failure_is_returned_and_records_no_coverage() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let start = "2030-03-01T00:00:00Z".parse().unwrap();
    let end = "2030-03-08T00:00:00Z".parse().unwrap();
    let error = offline_loader(&cache, "Helfer fehlt 🙈")
        .ensure_range(request(start, end))
        .await
        .unwrap_err();
    assert_eq!(error, "calendar service is unavailable: Helfer fehlt 🙈");
    assert!(!cache.range_is_fetched(start, end).unwrap());
    assert_eq!(cache.stats().unwrap().fetched_range_count, 0);
}

#[tokio::test]
async fn covered_range_needs_neither_the_backend_nor_a_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let start = "2030-03-01T00:00:00Z".parse().unwrap();
    let end = "2030-03-08T00:00:00Z".parse().unwrap();
    RangeLoader::new(Arc::new(MockBackend::seeded()), cache.clone())
        .ensure_range(request(start, end))
        .await
        .unwrap();
    let offline = offline_loader(&cache, "offline");
    assert!(
        offline
            .ensure_range(request(start, end))
            .await
            .unwrap()
            .is_none()
    );
    let inner = request(
        "2030-03-02T00:00:00Z".parse().unwrap(),
        "2030-03-03T00:00:00Z".parse().unwrap(),
    );
    assert!(offline.ensure_range(inner).await.unwrap().is_none());
    offline.refresh_range(inner).await.unwrap_err();
}

#[tokio::test]
async fn empty_or_reversed_request_needs_neither_the_backend_nor_a_snapshot() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let instant: Timestamp = "2030-03-01T00:00:00Z".parse().unwrap();
    let offline = offline_loader(&cache, "offline");
    assert!(
        offline
            .ensure_range(request(instant, instant))
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        offline
            .ensure_range(request(instant + SignedDuration::from_hours(24), instant))
            .await
            .unwrap()
            .is_none()
    );
    assert_eq!(cache.stats().unwrap().fetched_range_count, 0);
}

#[tokio::test]
async fn partial_coverage_fetches_only_the_gaps_and_merges_them() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let day = SignedDuration::from_hours(24);
    let start: Timestamp = "2030-03-01T00:00:00Z".parse().unwrap();
    cache
        .replace_events(start + day, start + day * 2, &[])
        .unwrap();
    cache
        .replace_events(start + day * 3, start + day * 4, &[])
        .unwrap();
    RangeLoader::new(Arc::new(MockBackend::seeded()), cache.clone())
        .ensure_range(request(start, start + day * 5))
        .await
        .unwrap();
    assert!(cache.range_is_fetched(start, start + day * 5).unwrap());
    assert_eq!(cache.stats().unwrap().fetched_range_count, 1);
}

#[tokio::test]
async fn local_dst_day_is_covered_exactly_by_its_utc_bounds() {
    let berlin = berlin();
    let day = |date: Date| {
        local_time::resolve(&berlin, date.at(0, 0, 0, 0))
            .earliest()
            .unwrap()
            .timestamp()
    };
    let date = date(2026, 10, 25);
    let (start, end) = (day(date), day(date.tomorrow().unwrap()));
    assert_eq!(end - start, SignedDuration::from_hours(25));
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    RangeLoader::new(Arc::new(MockBackend::seeded()), cache.clone())
        .ensure_range(RangeRequest {
            all_day_range: Some(CalendarDateRange {
                start_date: date,
                end_date_exclusive: date.tomorrow().unwrap(),
            }),
            ..request(start, end)
        })
        .await
        .unwrap();
    assert!(cache.range_is_fetched(start, end).unwrap());
    let second = SignedDuration::from_secs(1);
    assert_eq!(
        cache.missing_ranges(start - second, end + second).unwrap(),
        [
            DateRange {
                start: start - second,
                end: start,
            },
            DateRange {
                start: end,
                end: end + second,
            },
        ]
    );
}

#[tokio::test]
async fn a_failed_calendar_read_forgets_the_coverage_of_every_range() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let start = "2030-03-01T00:00:00Z".parse().unwrap();
    let middle = "2030-03-08T00:00:00Z".parse().unwrap();
    let end = "2030-03-15T00:00:00Z".parse().unwrap();
    cache.replace_events(start, end, &[]).unwrap();
    let ranges = vec![
        DateRange { start, end: middle },
        DateRange { start: middle, end },
    ];
    let error = offline_loader(&cache, "Helfer fehlt")
        .refresh_ranges(ranges)
        .await
        .unwrap_err();
    assert!(error.contains("Helfer fehlt"), "{error}");
    assert!(!cache.range_is_fetched(start, middle).unwrap());
    assert!(!cache.range_is_fetched(middle, end).unwrap());
}

#[tokio::test]
async fn a_write_of_another_process_gives_a_snapshot_to_a_refresh_and_a_covered_range() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("cache.db");
    let backend = Arc::new(MockBackend::seeded());
    // Two `Cache` values on one file stand for two agendr processes.
    let first = RangeLoader::new(
        Arc::<MockBackend>::clone(&backend),
        Cache::open(&path).unwrap(),
    );
    let second = RangeLoader::new(
        Arc::<MockBackend>::clone(&backend),
        Cache::open(&path).unwrap(),
    );
    let start = Timestamp::now() - SignedDuration::from_hours(7 * 24);
    let end = Timestamp::now() + SignedDuration::from_hours(7 * 24);
    let (loaded, _) = first
        .ensure_range(request(start, end))
        .await
        .unwrap()
        .unwrap();
    assert!(!loaded.events.is_empty());
    // The range is covered, but the second process has not seen the write of the first.
    let (seen, _) = second
        .ensure_range(request(start, end))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(seen.events.len(), loaded.events.len());
    assert!(
        second
            .ensure_range(request(start, end))
            .await
            .unwrap()
            .is_none()
    );

    // An event goes away in Calendar.app, and the first process refreshes first.
    backend.set_events_for_test(vec![]);
    let range = DateRange { start, end };
    let (changed, _) = first.refresh_changed(vec![range], None).await.unwrap();
    assert!(changed.unwrap().events.is_empty());
    // The second refresh writes no row, but the cache changed after its last snapshot.
    let (refreshed, _) = second.refresh_changed(vec![range], None).await.unwrap();
    assert!(refreshed.unwrap().events.is_empty());
    let (unchanged, _) = second.refresh_changed(vec![range], None).await.unwrap();
    assert!(unchanged.is_none());
}
