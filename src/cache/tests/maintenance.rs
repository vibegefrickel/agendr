use super::*;
use jiff::SignedDuration;

#[test]
fn prune_removes_events_outside_the_requested_window() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let mut old = event("old");
    old.id = "old".into();
    old.start = "2020-01-01T09:00:00Z".parse().unwrap();
    old.end = "2020-01-01T10:00:00Z".parse().unwrap();
    let mut current = event("current");
    current.id = "current".into();
    cache
        .replace_events(
            "2019-01-01T00:00:00Z".parse().unwrap(),
            "2027-01-01T00:00:00Z".parse().unwrap(),
            &[old, current],
        )
        .unwrap();
    let removed = cache
        .prune_outside(
            "2026-01-01T00:00:00Z".parse().unwrap(),
            "2027-01-01T00:00:00Z".parse().unwrap(),
        )
        .unwrap();
    assert_eq!(removed, 1);
    assert_eq!(cache.load_snapshot().unwrap().events.len(), 1);
}

/// Fills the cache with 200 events with long notes. The WAL stays below the auto-checkpoint.
fn fill_with_large_events(cache: &Cache) -> (Timestamp, Timestamp) {
    let start: Timestamp = "2026-08-01T00:00:00Z".parse().unwrap();
    let end = start + SignedDuration::from_hours(30 * 24);
    let events = (0..200)
        .map(|index| Event {
            notes: "x".repeat(2000),
            ..event_between(
                &format!("event-{index}"),
                "Fixture",
                start + SignedDuration::from_hours(index),
                start + SignedDuration::from_hours(index + 1),
            )
        })
        .collect::<Vec<_>>();
    cache.replace_events(start, end, &events).unwrap();
    (start, end)
}

#[test]
fn stats_count_the_wal_file_that_another_connection_keeps() {
    let (_dir, cache) = temporary_cache();
    // The last connection that closes checkpoints the WAL. This one stays open.
    let other = Connection::open(cache.path()).unwrap();
    other
        .query_row("SELECT COUNT(*) FROM events", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap();
    fill_with_large_events(&cache);

    let wal = file_size(Path::new(&format!("{}-wal", cache.path().display())));
    assert!(wal > 0);
    assert_eq!(cache.stats().unwrap().bytes, file_size(cache.path()) + wal);
}

#[test]
fn vacuum_shrinks_the_file_while_another_connection_stays_open() {
    let (_dir, cache) = temporary_cache();
    let other = Connection::open(cache.path()).unwrap();
    other
        .query_row("SELECT COUNT(*) FROM events", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap();
    let (start, end) = fill_with_large_events(&cache);
    cache.replace_events(start, end, &[]).unwrap();
    let before = cache.stats().unwrap().bytes;

    cache.vacuum().unwrap();

    assert_eq!(
        file_size(Path::new(&format!("{}-wal", cache.path().display()))),
        0
    );
    let after = cache.stats().unwrap().bytes;
    assert!(after * 4 < before, "{before} -> {after} bytes");
}

#[test]
fn prune_counts_the_removed_events_and_drops_outside_coverage() {
    let (_dir, cache) = temporary_cache();
    let start: Timestamp = "2026-08-01T00:00:00Z".parse().unwrap();
    let day = SignedDuration::from_hours(24);
    let events = (0..5)
        .map(|index| {
            let event_start = start + day * index;
            event_between(
                &format!("event-{index}"),
                "Tag",
                event_start,
                event_start + SignedDuration::from_hours(1),
            )
        })
        .collect::<Vec<_>>();
    cache
        .replace_events(start, start + day * 5, &events)
        .unwrap();
    cache
        .replace_events(start + day * 10, start + day * 11, &[])
        .unwrap();
    let removed = cache.prune_outside(start + day, start + day * 3).unwrap();
    assert_eq!(removed, 3);
    assert_eq!(cache.load_snapshot().unwrap().events.len(), 2);
    assert_eq!(cache.stats().unwrap().fetched_range_count, 1);
    assert!(
        !cache
            .range_is_fetched(start + day * 10, start + day * 11)
            .unwrap()
    );
}

#[test]
fn prune_clips_a_fetched_range_that_crosses_the_window_edge() {
    let (_dir, cache) = temporary_cache();
    let start: Timestamp = "2026-08-01T00:00:00Z".parse().unwrap();
    let day = SignedDuration::from_hours(24);
    cache.replace_events(start, start + day * 5, &[]).unwrap();
    cache.prune_outside(start + day, start + day * 3).unwrap();
    assert!(
        cache
            .range_is_fetched(start + day, start + day * 3)
            .unwrap()
    );
    assert_eq!(
        cache.missing_ranges(start, start + day * 5).unwrap(),
        [
            DateRange {
                start,
                end: start + day,
            },
            DateRange {
                start: start + day * 3,
                end: start + day * 5,
            },
        ]
    );
}

#[test]
fn empty_cache_stats_report_the_current_schema_and_no_events() {
    let (_dir, cache) = temporary_cache();
    let stats = cache.stats().unwrap();
    assert_eq!(stats.event_count, 0);
    assert_eq!(stats.calendar_count, 0);
    assert_eq!(stats.oldest_event, None);
    assert_eq!(stats.newest_event, None);
    assert_eq!(stats.schema_version, CACHE_SCHEMA_VERSION);
    assert!(stats.bytes > 0);
    assert_eq!(cache.schema_version().unwrap(), CACHE_SCHEMA_VERSION);
    cache.vacuum().unwrap();
    assert!(cache.path().ends_with("cache.db"));
}

#[test]
fn a_prune_with_a_kept_range_deletes_only_the_outside_events_that_do_not_overlap_it() {
    let (_dir, cache) = temporary_cache();
    let start: Timestamp = "2026-08-01T00:00:00Z".parse().unwrap();
    let day = SignedDuration::from_hours(24);
    let events = (0..5)
        .map(|index| {
            let event_start = start + day * index;
            event_between(
                &format!("event-{index}"),
                "Tag",
                event_start,
                event_start + SignedDuration::from_hours(1),
            )
        })
        .collect::<Vec<_>>();
    cache
        .replace_events(start, start + day * 5, &events)
        .unwrap();
    let keep = DateRange {
        start: start + day * 4,
        end: start + day * 5,
    };

    let released = cache
        .prune_outside_keeping(start + day, start + day * 3, Some(keep))
        .unwrap();

    let ids = cache
        .load_snapshot()
        .unwrap()
        .events
        .into_iter()
        .map(|event| event.id)
        .collect::<Vec<_>>();
    assert_eq!(ids, ["event-1", "event-2", "event-4"]);
    assert_eq!(released.len(), 2);
}
