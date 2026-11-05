use super::*;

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
        reason: RangeReason::VisibleMonth,
        priority: RangePriority::Interactive,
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
            start_date: chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            end_date_exclusive: chrono::NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
        }),
        reason: RangeReason::VisibleDay,
        priority: RangePriority::Critical,
    };
    let snapshot = loader.ensure_range(request).await.unwrap();
    let event = snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-all-day-shifted")
        .unwrap();
    assert_eq!(
        event.all_day_date_range(),
        Some((
            chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            chrono::NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
        ))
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
            start_date: chrono::NaiveDate::from_ymd_opt(2026, 8, 27).unwrap(),
            end_date_exclusive: chrono::NaiveDate::from_ymd_opt(2026, 8, 28).unwrap(),
        }),
        reason: RangeReason::VisibleDay,
        priority: RangePriority::Interactive,
    };
    let template = backend
        .events(
            Utc::now() - chrono::Duration::days(7),
            Utc::now() + chrono::Duration::days(7),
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

    let snapshot = RangeLoader::new(backend, cache.clone())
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
async fn covered_range_loads_from_the_cache_without_the_backend() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let start = "2030-03-01T00:00:00Z".parse().unwrap();
    let end = "2030-03-08T00:00:00Z".parse().unwrap();
    RangeLoader::new(Arc::new(MockBackend::seeded()), cache.clone())
        .ensure_range(request(start, end))
        .await
        .unwrap();
    let offline = offline_loader(&cache, "offline");
    let snapshot = offline.ensure_range(request(start, end)).await.unwrap();
    assert!(!snapshot.calendars.is_empty());
    let inner = request(
        "2030-03-02T00:00:00Z".parse().unwrap(),
        "2030-03-03T00:00:00Z".parse().unwrap(),
    );
    assert!(offline.ensure_range(inner).await.is_ok());
    assert!(offline.refresh_range(inner).await.is_err());
}

#[tokio::test]
async fn empty_or_reversed_request_reads_the_cache_without_the_backend() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let instant: DateTime<Utc> = "2030-03-01T00:00:00Z".parse().unwrap();
    let offline = offline_loader(&cache, "offline");
    let snapshot = offline
        .ensure_range(request(instant, instant))
        .await
        .unwrap();
    assert!(snapshot.events.is_empty());
    assert!(
        offline
            .ensure_range(request(instant + chrono::Duration::days(1), instant))
            .await
            .is_ok()
    );
    assert_eq!(cache.stats().unwrap().fetched_range_count, 0);
}

#[tokio::test]
async fn partial_coverage_fetches_only_the_gaps_and_merges_them() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let day = chrono::Duration::days(1);
    let start: DateTime<Utc> = "2030-03-01T00:00:00Z".parse().unwrap();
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
    let berlin = chrono_tz::Europe::Berlin;
    let day = |date: chrono::NaiveDate| {
        use chrono::TimeZone as _;
        berlin
            .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
            .earliest()
            .unwrap()
            .with_timezone(&Utc)
    };
    let date = chrono::NaiveDate::from_ymd_opt(2026, 10, 25).unwrap();
    let (start, end) = (day(date), day(date.succ_opt().unwrap()));
    assert_eq!(end - start, chrono::Duration::hours(25));
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    RangeLoader::new(Arc::new(MockBackend::seeded()), cache.clone())
        .ensure_range(RangeRequest {
            all_day_range: Some(CalendarDateRange {
                start_date: date,
                end_date_exclusive: date.succ_opt().unwrap(),
            }),
            ..request(start, end)
        })
        .await
        .unwrap();
    assert!(cache.range_is_fetched(start, end).unwrap());
    let second = chrono::Duration::seconds(1);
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
