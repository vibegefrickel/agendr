use super::*;
use jiff::{SignedDuration, civil::date};

#[test]
fn snapshot_round_trip_and_search() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let calendar = CalendarInfo {
        id: "cal-1".into(),
        source_id: "source-1".into(),
        permissions: crate::model::CalendarPermissions::default(),
        title: "Work".into(),
        account: "iCloud".into(),
        provider: "iCloud".into(),
        color: "#3366FF".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    };
    cache.save_calendars(&[calendar]).unwrap();
    let events = (0..10)
        .map(|index| {
            let mut event = event(&format!("Architecture review {index}"));
            event.id = format!("event-{index}");
            event
        })
        .collect::<Vec<_>>();
    cache
        .replace_events(
            "2026-01-01T00:00:00Z".parse().unwrap(),
            "2027-01-01T00:00:00Z".parse().unwrap(),
            &events,
        )
        .unwrap();
    let snapshot = cache.load_snapshot().unwrap();
    assert_eq!(snapshot.events.len(), 10);
}

#[test]
fn diagnostic_day_query_reads_timed_and_trusted_all_day_rows_without_guessing_dates() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let mut timed = event("Timed");
    timed.id = "timed".into();
    timed.start = "2026-08-27T08:00:00Z".parse().unwrap();
    timed.end = "2026-08-27T09:00:00Z".parse().unwrap();
    let mut all_day = event("All day");
    all_day.id = "all-day".into();
    all_day.all_day = true;
    all_day.all_day_start_date = Some(date(2026, 8, 27));
    all_day.all_day_end_date_exclusive = Some(date(2026, 8, 28));
    // The UTC instants fall outside the day. Thus a match comes from the all-day dates.
    all_day.start = "2026-08-26T00:00:00Z".parse().unwrap();
    all_day.end = "2026-08-26T23:59:59Z".parse().unwrap();
    cache
        .replace_events(
            "2026-08-01T00:00:00Z".parse().unwrap(),
            "2026-09-01T00:00:00Z".parse().unwrap(),
            &[timed, all_day],
        )
        .unwrap();

    let events = cache
        .events_intersecting_diagnostic_day(
            "2026-08-27T00:00:00Z".parse().unwrap(),
            "2026-08-28T00:00:00Z".parse().unwrap(),
            date(2026, 8, 27),
            date(2026, 8, 28),
        )
        .unwrap();
    assert_eq!(
        events
            .iter()
            .map(|event| event.id.as_str())
            .collect::<Vec<_>>(),
        ["all-day", "timed"]
    );
}

#[test]
fn all_day_date_metadata_survives_cache_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let mut all_day = event("All-day metadata");
    all_day.all_day = true;
    // The UTC instants do not give the all-day dates. The dates must come back from the stored
    // JSON.
    all_day.start = "2026-09-09T00:00:00Z".parse().unwrap();
    all_day.end = "2026-09-10T00:00:00Z".parse().unwrap();
    all_day.all_day_start_date = Some(date(2026, 9, 10));
    all_day.all_day_end_date_exclusive = Some(date(2026, 9, 13));
    all_day.has_recurrence = true;
    all_day.recurrence = vec![RecurrenceRule {
        frequency: RecurrenceFrequency::Daily,
        interval: 1,
        days_of_week: vec![],
        occurrence_count: None,
        end_date: None,
    }];
    cache
        .replace_events(
            "2026-09-01T00:00:00Z".parse().unwrap(),
            "2026-10-01T00:00:00Z".parse().unwrap(),
            &[all_day],
        )
        .unwrap();
    let event = cache.load_snapshot().unwrap().events.remove(0);
    assert_eq!(
        event.all_day_date_range(),
        Some((date(2026, 9, 10), date(2026, 9, 13),))
    );
    assert!(event.has_recurrence);
    assert_eq!(event.recurrence.len(), 1);
    assert_eq!(event.recurrence[0].frequency, RecurrenceFrequency::Daily);
}

#[test]
fn broad_refresh_keeps_each_recurring_occurrence_with_a_shared_provider_id() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let start: Timestamp = "2026-08-20T00:00:00Z".parse().unwrap();
    let end: Timestamp = "2026-09-11T00:00:00Z".parse().unwrap();
    let events = [0_i64, 1, 4, 5, 6, 7, 8, 11, 12, 13, 14, 15]
        .into_iter()
        .map(|offset| {
            let mut occurrence = event("Dev Stand-up");
            occurrence.provider_id = Some("dev-provider".into());
            occurrence.series_id = Some("dev-series".into());
            occurrence.has_recurrence = true;
            occurrence.start =
                start + SignedDuration::from_hours(24 * offset) + SignedDuration::from_hours(7);
            occurrence.end = occurrence.start + SignedDuration::from_mins(15);
            occurrence.id = format!("occ-v1:dev-provider:{:020}", occurrence.start.as_second());
            occurrence
        })
        .collect::<Vec<_>>();
    cache.replace_events(start, end, &events).unwrap();
    let snapshot = cache.load_snapshot().unwrap();
    assert_eq!(snapshot.events.len(), events.len());
    assert_eq!(
        usize::try_from(cache.stats().unwrap().event_count).unwrap(),
        events.len()
    );
    assert!(snapshot.events.iter().any(|event| {
        event.start == "2026-08-27T07:00:00Z".parse::<Timestamp>().unwrap()
            && event.provider_id.as_deref() == Some("dev-provider")
    }));
    // The same response a second time changes nothing.
    cache.replace_events(start, end, &events).unwrap();
    assert_eq!(
        usize::try_from(cache.stats().unwrap().event_count).unwrap(),
        events.len()
    );
}

#[test]
fn refresh_removes_a_deleted_zero_length_event_at_the_range_start() {
    let (_dir, cache) = temporary_cache();
    let start: Timestamp = "2026-08-21T00:00:00Z".parse().unwrap();
    let end = start + SignedDuration::from_hours(24);
    let marker = event_between("marker", "Meilenstein", start, start);
    cache.replace_events(start, end, &[marker]).unwrap();
    assert_eq!(cache.load_snapshot().unwrap().events.len(), 1);
    cache.replace_events(start, end, &[]).unwrap();
    assert!(cache.load_snapshot().unwrap().events.is_empty());
}

#[test]
fn refresh_writes_only_the_changed_and_the_deleted_rows() {
    let (_dir, cache) = temporary_cache();
    let start: Timestamp = "2026-08-21T00:00:00Z".parse().unwrap();
    let end = start + SignedDuration::from_hours(24);
    let hour = |hours: i64| start + SignedDuration::from_hours(hours);
    let outside = event_between("outside", "Outside", hour(30), hour(31));
    cache
        .replace_events(hour(24), hour(48), &[outside])
        .unwrap();
    let kept = event_between("kept", "Kept", hour(1), hour(2));
    let changed = event_between("changed", "Before", hour(3), hour(4));
    let deleted = event_between("deleted", "Deleted", hour(5), hour(6));
    let all = [kept.clone(), changed.clone(), deleted];
    assert_eq!(cache.replace_events(start, end, &all).unwrap(), 3);

    assert_eq!(cache.replace_events(start, end, &all).unwrap(), 0);

    let renamed = Event {
        title: "After".into(),
        ..changed
    };
    assert_eq!(
        cache.replace_events(start, end, &[kept, renamed]).unwrap(),
        2
    );
    let titles = cache
        .load_snapshot()
        .unwrap()
        .events
        .into_iter()
        .map(|event| event.title)
        .collect::<Vec<_>>();
    assert_eq!(titles, ["Kept", "After", "Outside"]);
}

#[test]
fn authorization_round_trips_and_defaults_to_not_determined() {
    let (_dir, cache) = temporary_cache();
    let snapshot = cache.load_snapshot().unwrap();
    assert_eq!(snapshot.authorization, AuthorizationStatus::NotDetermined);
    assert_eq!(snapshot.updated_at, None);
    cache
        .save_authorization(AuthorizationStatus::FullAccess)
        .unwrap();
    assert_eq!(
        cache.load_snapshot().unwrap().authorization,
        AuthorizationStatus::FullAccess
    );
}

#[test]
fn unreadable_metadata_values_fall_back_to_the_defaults() {
    let (_dir, cache) = temporary_cache();
    cache
        .with_connection(|conn| {
            conn.execute_batch(
                "INSERT INTO metadata(key,value) VALUES('authorization','\"sometimes\"');
                     INSERT INTO metadata(key,value) VALUES('updated_at','gestern');",
            )?;
            Ok(())
        })
        .unwrap();
    let snapshot = cache.load_snapshot().unwrap();
    assert_eq!(snapshot.authorization, AuthorizationStatus::NotDetermined);
    assert_eq!(snapshot.updated_at, None);
}

#[test]
fn unreadable_event_row_fails_the_snapshot_instead_of_dropping_it() {
    let (_dir, cache) = temporary_cache();
    cache
        .with_connection(|conn| {
            conn.execute_batch(
                "INSERT INTO events(id,calendar_id,title,starts_at,ends_at,search_text,raw_json)
                     VALUES('broken','cal-1','x','2026','2026','x','{not json');",
            )?;
            Ok(())
        })
        .unwrap();
    cache.load_snapshot().unwrap_err();
}

#[test]
fn one_event_reads_by_its_id_without_the_other_rows() {
    let (_dir, cache) = temporary_cache();
    let stored = event("Standup");
    cache
        .replace_events(stored.start, stored.end, std::slice::from_ref(&stored))
        .unwrap();
    cache
        .with_connection(|conn| {
            conn.execute_batch(
                "INSERT INTO events(id,calendar_id,title,starts_at,ends_at,search_text,raw_json)
                     VALUES('broken','cal-1','x','2026','2026','x','{not json');",
            )?;
            Ok(())
        })
        .unwrap();

    assert_eq!(cache.event(&stored.id).unwrap(), Some(stored));
    assert_eq!(cache.event("missing").unwrap(), None);
    cache.event("broken").unwrap_err();
}

#[test]
fn the_diagnostic_day_holds_a_zero_length_event_at_the_day_start() {
    let (_dir, cache) = temporary_cache();
    let start: Timestamp = "2026-08-27T00:00:00Z".parse().unwrap();
    let mut zero = event("Zero");
    zero.id = "zero".into();
    zero.start = start;
    zero.end = start;
    cache
        .replace_events(
            "2026-08-01T00:00:00Z".parse().unwrap(),
            "2026-09-01T00:00:00Z".parse().unwrap(),
            &[zero],
        )
        .unwrap();
    let events = cache
        .events_intersecting_diagnostic_day(
            start,
            "2026-08-28T00:00:00Z".parse().unwrap(),
            date(2026, 8, 27),
            date(2026, 8, 28),
        )
        .unwrap();
    assert_eq!(events.len(), 1);
}
