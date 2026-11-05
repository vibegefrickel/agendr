use super::*;

#[test]
fn records_successfully_fetched_empty_ranges() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let start: DateTime<Utc> = "2028-09-01T00:00:00Z".parse().unwrap();
    let end: DateTime<Utc> = "2028-10-01T00:00:00Z".parse().unwrap();
    cache.replace_events(start, end, &[]).unwrap();
    assert!(cache.range_is_fetched(start, end).unwrap());
    assert_eq!(cache.stats().unwrap().fetched_range_count, 1);
}

#[test]
fn authoritative_refresh_preserves_an_overlapping_multiday_event() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let mut overnight = event("overnight");
    overnight.start = "2026-08-23T23:00:00Z".parse().unwrap();
    overnight.end = "2026-08-24T02:00:00Z".parse().unwrap();
    let start = "2026-08-24T00:00:00Z".parse().unwrap();
    let end = "2026-08-25T00:00:00Z".parse().unwrap();

    // EventKit returns each event that overlaps the interval, also an event that starts before
    // it.
    cache
        .replace_events(start, end, &[overnight.clone()])
        .unwrap();
    let snapshot = cache.load_snapshot().unwrap();
    assert_eq!(snapshot.events, vec![overnight]);
}

#[test]
fn coverage_detects_gaps_and_merges_adjacent_fetches() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let first_start: DateTime<Utc> = "2028-09-01T00:00:00Z".parse().unwrap();
    let first_end: DateTime<Utc> = "2028-09-10T00:00:00Z".parse().unwrap();
    let second_start: DateTime<Utc> = "2028-09-20T00:00:00Z".parse().unwrap();
    let second_end: DateTime<Utc> = "2028-10-01T00:00:00Z".parse().unwrap();
    cache.replace_events(first_start, first_end, &[]).unwrap();
    cache.replace_events(second_start, second_end, &[]).unwrap();
    assert!(!cache.range_is_fetched(first_start, second_end).unwrap());
    cache.replace_events(first_end, second_start, &[]).unwrap();
    assert!(cache.range_is_fetched(first_start, second_end).unwrap());
    assert_eq!(cache.stats().unwrap().fetched_range_count, 1);
}

#[test]
fn fetched_ranges_from_clips_loaded_coverage_without_filling_gaps() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let first_start: DateTime<Utc> = "2026-09-01T00:00:00Z".parse().unwrap();
    let first_end: DateTime<Utc> = "2026-09-10T00:00:00Z".parse().unwrap();
    let second_start: DateTime<Utc> = "2026-09-20T00:00:00Z".parse().unwrap();
    let second_end: DateTime<Utc> = "2026-10-01T00:00:00Z".parse().unwrap();
    cache.replace_events(first_start, first_end, &[]).unwrap();
    cache.replace_events(second_start, second_end, &[]).unwrap();
    let affected: DateTime<Utc> = "2026-09-05T00:00:00Z".parse().unwrap();
    assert_eq!(
        cache.fetched_ranges_from(affected).unwrap(),
        vec![
            DateRange {
                start: affected,
                end: first_end
            },
            DateRange {
                start: second_start,
                end: second_end
            },
        ]
    );
    assert!(!cache.range_is_fetched(first_end, second_start).unwrap());
}

#[test]
fn returns_only_the_missing_gap_for_partially_covered_range() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let requested_start: DateTime<Utc> = "2028-09-01T00:00:00Z".parse().unwrap();
    let requested_end: DateTime<Utc> = "2028-10-01T00:00:00Z".parse().unwrap();
    cache
        .replace_events(
            requested_start,
            "2028-09-10T00:00:00Z".parse().unwrap(),
            &[],
        )
        .unwrap();
    cache
        .replace_events("2028-09-20T00:00:00Z".parse().unwrap(), requested_end, &[])
        .unwrap();
    assert_eq!(
        cache
            .missing_ranges(requested_start, requested_end)
            .unwrap(),
        vec![DateRange {
            start: "2028-09-10T00:00:00Z".parse().unwrap(),
            end: "2028-09-20T00:00:00Z".parse().unwrap(),
        }]
    );
}

#[test]
fn empty_or_reversed_ranges_are_never_fetched_and_never_missing() {
    let (_dir, cache) = temporary_cache();
    let instant: DateTime<Utc> = "2026-08-21T00:00:00Z".parse().unwrap();
    cache
        .replace_events(instant, instant + chrono::Duration::days(1), &[])
        .unwrap();
    assert!(!cache.range_is_fetched(instant, instant).unwrap());
    assert!(
        !cache
            .range_is_fetched(instant + chrono::Duration::hours(1), instant)
            .unwrap()
    );
    assert!(cache.missing_ranges(instant, instant).unwrap().is_empty());
    assert!(
        cache
            .missing_ranges(instant + chrono::Duration::hours(1), instant)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn coverage_is_half_open_at_both_ends() {
    let (_dir, cache) = temporary_cache();
    let start: DateTime<Utc> = "2026-08-21T00:00:00Z".parse().unwrap();
    let end = start + chrono::Duration::days(1);
    cache.replace_events(start, end, &[]).unwrap();
    assert!(cache.range_is_fetched(start, end).unwrap());
    let second = chrono::Duration::seconds(1);
    assert!(!cache.range_is_fetched(start - second, end).unwrap());
    assert!(!cache.range_is_fetched(start, end + second).unwrap());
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
    assert_eq!(
        cache.missing_ranges(end, end + second).unwrap(),
        [DateRange {
            start: end,
            end: end + second,
        }]
    );
}

#[test]
fn local_dst_days_are_covered_by_their_23_and_25_hour_utc_bounds() {
    let berlin = chrono_tz::Europe::Berlin;
    let (_dir, cache) = temporary_cache();
    let spring = local_day(&berlin, NaiveDate::from_ymd_opt(2026, 3, 29).unwrap());
    let autumn = local_day(&berlin, NaiveDate::from_ymd_opt(2026, 10, 25).unwrap());
    assert_eq!(spring.1 - spring.0, chrono::Duration::hours(23));
    assert_eq!(autumn.1 - autumn.0, chrono::Duration::hours(25));
    // 02:30 CET exists only after the clocks go back, at 01:30 UTC.
    let repeated: DateTime<Utc> = "2026-10-25T01:30:00Z".parse().unwrap();
    let late = event_between(
        "repeated-hour",
        "Zweites 02:30",
        repeated,
        repeated + chrono::Duration::minutes(30),
    );
    cache.replace_events(autumn.0, autumn.1, &[late]).unwrap();
    cache.replace_events(spring.0, spring.1, &[]).unwrap();
    assert!(cache.range_is_fetched(autumn.0, autumn.1).unwrap());
    assert!(cache.range_is_fetched(spring.0, spring.1).unwrap());
    let previous = local_day(&berlin, NaiveDate::from_ymd_opt(2026, 10, 24).unwrap());
    assert_eq!(previous.1, autumn.0);
    assert_eq!(
        cache.missing_ranges(previous.0, autumn.1).unwrap(),
        [DateRange {
            start: previous.0,
            end: previous.1,
        }]
    );
    assert_eq!(
        cache
            .events_intersecting_diagnostic_day(
                autumn.0,
                autumn.1,
                NaiveDate::from_ymd_opt(2026, 10, 25).unwrap(),
                NaiveDate::from_ymd_opt(2026, 10, 26).unwrap(),
            )
            .unwrap()
            .len(),
        1
    );
}
