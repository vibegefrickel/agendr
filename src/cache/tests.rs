use super::recovery::{free_path, is_sqlite_corruption};
use super::schema::CACHE_SCHEMA_VERSION;
use super::*;
use crate::model::{
    AuthorizationStatus, Availability, CalendarInfo, Event, InvitationStatus, RecurrenceFrequency,
    RecurrenceRule, TimeZoneProvenance,
};
use chrono::NaiveDate;

fn event(title: &str) -> Event {
    Event {
        id: "event-1".into(),
        provider_id: Some("event-1".into()),
        series_id: None,
        calendar_id: "cal-1".into(),
        title: title.into(),
        start: "2026-08-21T09:00:00Z".parse().unwrap(),
        end: "2026-08-21T10:00:00Z".parse().unwrap(),
        all_day: false,
        all_day_start_date: None,
        all_day_end_date_exclusive: None,
        location: "Berlin".into(),
        notes: "migration plan".into(),
        url: String::new(),
        time_zone: "Europe/Berlin".into(),
        time_zone_provenance: TimeZoneProvenance::Unknown,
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
    assert_eq!(cache.search("migration berlin", 10).unwrap().len(), 10);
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
    all_day.all_day_start_date = Some(NaiveDate::from_ymd_opt(2026, 8, 27).unwrap());
    all_day.all_day_end_date_exclusive = Some(NaiveDate::from_ymd_opt(2026, 8, 28).unwrap());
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
            NaiveDate::from_ymd_opt(2026, 8, 27).unwrap(),
            NaiveDate::from_ymd_opt(2026, 8, 28).unwrap(),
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
    all_day.all_day_start_date = Some(NaiveDate::from_ymd_opt(2026, 9, 10).unwrap());
    all_day.all_day_end_date_exclusive = Some(NaiveDate::from_ymd_opt(2026, 9, 13).unwrap());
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
        Some((
            NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
        ))
    );
    assert!(event.has_recurrence);
    assert_eq!(event.recurrence.len(), 1);
    assert_eq!(event.recurrence[0].frequency, RecurrenceFrequency::Daily);
}

#[test]
fn initializes_a_versioned_schema_and_passes_integrity_check() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    assert_eq!(cache.schema_version().unwrap(), CACHE_SCHEMA_VERSION);
    cache.health_check().unwrap();
}

#[test]
fn migrates_a_v1_cache_without_losing_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    Cache::open(&path).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute_batch("DROP TABLE fetched_ranges; PRAGMA user_version=1;")
        .unwrap();

    let cache = Cache::open(&path).unwrap();
    assert_eq!(cache.schema_version().unwrap(), CACHE_SCHEMA_VERSION);
    cache
        .replace_events(
            "2026-01-01T00:00:00Z".parse().unwrap(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
            &[],
        )
        .unwrap();
    assert!(
        cache
            .range_is_fetched(
                "2026-01-01T00:00:00Z".parse().unwrap(),
                "2026-02-01T00:00:00Z".parse().unwrap(),
            )
            .unwrap()
    );
}

#[test]
fn refuses_a_future_schema_without_quarantining_or_replacing_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    Cache::open(&path).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute_batch("PRAGMA user_version=4;")
        .unwrap();

    let error = Cache::open_with_recovery(&path).unwrap_err();
    assert!(error.to_string().contains("newer than this agendr release"));
    assert!(path.is_file());
    assert!(std::fs::read_dir(dir.path()).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".corrupt.")
    }));
}

#[test]
fn quarantines_corrupted_database_and_companion_files_before_recreating_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    std::fs::write(format!("{}-wal", path.display()), "bad wal").unwrap();
    std::fs::write(format!("{}-shm", path.display()), "bad shm").unwrap();

    let (cache, recovery) = Cache::open_with_recovery(&path).unwrap();
    cache.health_check().unwrap();
    assert!(
        path.is_file(),
        "a fresh cache replaces the quarantined file"
    );
    let recovery = recovery.expect("corruption must be reported to the caller");
    assert_eq!(recovery.quarantined_paths.len(), 3);
    for path in recovery.quarantined_paths {
        assert!(path.is_file());
        assert!(path.to_string_lossy().contains(".corrupt."));
    }
    assert!(!PathBuf::from(format!("{}-wal", path.display())).exists());
    assert!(!PathBuf::from(format!("{}-shm", path.display())).exists());
}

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
fn keeps_user_calendar_visibility_during_metadata_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let mut calendar = CalendarInfo {
        id: "cal-1".into(),
        source_id: "source-1".into(),
        permissions: crate::model::CalendarPermissions::default(),
        title: "Work".into(),
        account: String::new(),
        provider: "Local".into(),
        color: "#fff".into(),
        is_writable: true,
        enabled: true,
    };
    cache.save_calendars(&[calendar.clone()]).unwrap();
    cache.set_calendar_enabled("cal-1", false).unwrap();
    calendar.title = "Renamed".into();
    cache.save_calendars(&[calendar]).unwrap();
    let snapshot = cache.load_snapshot().unwrap();
    assert!(!snapshot.calendars[0].enabled);
    assert_eq!(snapshot.calendars[0].title, "Renamed");
}

#[test]
fn metadata_refresh_prunes_deleted_calendar_visibility_and_events() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let calendar = CalendarInfo {
        id: "cal-delete".into(),
        source_id: "source-1".into(),
        permissions: crate::model::CalendarPermissions::default(),
        title: "Delete Me".into(),
        account: String::new(),
        provider: "Local".into(),
        color: "#fff".into(),
        is_writable: true,
        enabled: true,
    };
    cache.save_calendars(&[calendar]).unwrap();
    cache.set_calendar_enabled("cal-delete", false).unwrap();
    let mut deleted_event = event("orphan");
    deleted_event.calendar_id = "cal-delete".into();
    cache
        .replace_events(
            "2026-01-01T00:00:00Z".parse().unwrap(),
            "2027-01-01T00:00:00Z".parse().unwrap(),
            &[deleted_event],
        )
        .unwrap();

    // A calendar list without the ID means that the calendar is gone. Its visibility and its
    // events go away too.
    let replacement = CalendarInfo {
        id: "cal-remaining".into(),
        source_id: "source-1".into(),
        permissions: crate::model::CalendarPermissions::default(),
        title: "Remaining".into(),
        account: String::new(),
        provider: "Local".into(),
        color: "#fff".into(),
        is_writable: true,
        enabled: true,
    };
    cache.save_calendars(&[replacement]).unwrap();
    let snapshot = cache.load_snapshot().unwrap();
    assert_eq!(snapshot.calendars.len(), 1);
    assert_eq!(snapshot.calendars[0].id, "cal-remaining");
    assert!(snapshot.events.is_empty());
}

#[test]
fn broad_refresh_keeps_each_recurring_occurrence_with_a_shared_provider_id() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let start: DateTime<Utc> = "2026-08-20T00:00:00Z".parse().unwrap();
    let end: DateTime<Utc> = "2026-09-11T00:00:00Z".parse().unwrap();
    let events = [0_i64, 1, 4, 5, 6, 7, 8, 11, 12, 13, 14, 15]
        .into_iter()
        .map(|offset| {
            let mut occurrence = event("Dev Stand-up");
            occurrence.provider_id = Some("dev-provider".into());
            occurrence.series_id = Some("dev-series".into());
            occurrence.has_recurrence = true;
            occurrence.start = start + chrono::Duration::days(offset) + chrono::Duration::hours(7);
            occurrence.end = occurrence.start + chrono::Duration::minutes(15);
            occurrence.id = format!("occ-v1:dev-provider:{:020}", occurrence.start.timestamp());
            occurrence
        })
        .collect::<Vec<_>>();
    cache.replace_events(start, end, &events).unwrap();
    let snapshot = cache.load_snapshot().unwrap();
    assert_eq!(snapshot.events.len(), events.len());
    assert_eq!(cache.stats().unwrap().event_count as usize, events.len());
    assert!(snapshot.events.iter().any(|event| {
        event.start == "2026-08-27T07:00:00Z".parse::<DateTime<Utc>>().unwrap()
            && event.provider_id.as_deref() == Some("dev-provider")
    }));
    // The same response a second time changes nothing.
    cache.replace_events(start, end, &events).unwrap();
    assert_eq!(cache.stats().unwrap().event_count as usize, events.len());
}

/// Opens a new cache in a temporary directory. The directory lives as long as the returned guard.
fn temporary_cache() -> (tempfile::TempDir, Cache) {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    (dir, cache)
}

/// Gives the UTC bounds of one local calendar day in `time_zone`.
fn local_day<Tz: chrono::TimeZone>(
    time_zone: &Tz,
    date: NaiveDate,
) -> (DateTime<Utc>, DateTime<Utc>) {
    let midnight = |day: NaiveDate| {
        time_zone
            .from_local_datetime(&day.and_hms_opt(0, 0, 0).unwrap())
            .earliest()
            .unwrap()
            .with_timezone(&Utc)
    };
    (midnight(date), midnight(date.succ_opt().unwrap()))
}

/// Builds an event with its own ID between two UTC instants.
fn event_between(id: &str, title: &str, start: DateTime<Utc>, end: DateTime<Utc>) -> Event {
    Event {
        id: id.into(),
        start,
        end,
        ..event(title)
    }
}

#[test]
fn search_with_a_zero_limit_or_an_empty_query_finds_nothing() {
    let (_dir, cache) = temporary_cache();
    cache
        .replace_events(
            "2026-08-21T00:00:00Z".parse().unwrap(),
            "2026-08-22T00:00:00Z".parse().unwrap(),
            &[event("Review")],
        )
        .unwrap();
    assert!(cache.search("review", 0).unwrap().is_empty());
    assert!(cache.search("", 10).unwrap().is_empty());
    assert!(cache.search(" \t\n", 10).unwrap().is_empty());
    assert_eq!(cache.search("review", 1).unwrap().len(), 1);
}

#[test]
fn search_matches_every_word_without_case_also_for_umlauts() {
    let (_dir, cache) = temporary_cache();
    let start: DateTime<Utc> = "2026-08-21T09:00:00Z".parse().unwrap();
    let mut greeting = event_between(
        "greeting",
        "Grüße an JÜRGEN 🎂",
        start,
        start + chrono::Duration::hours(1),
    );
    greeting.attendees = vec![crate::model::Attendee {
        name: "Örs".into(),
        email: "Oers@Example.org".into(),
        ..crate::model::Attendee::default()
    }];
    let other = event_between(
        "other",
        "Grüße an Anna",
        start + chrono::Duration::hours(2),
        start + chrono::Duration::hours(3),
    );
    cache
        .replace_events(start, start + chrono::Duration::days(1), &[greeting, other])
        .unwrap();
    let ids = |query: &str| {
        cache
            .search(query, 10)
            .unwrap()
            .into_iter()
            .map(|event| event.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids("GRÜSSE"), Vec::<String>::new());
    assert_eq!(ids("grüße"), ["greeting", "other"]);
    assert_eq!(ids("jürgen 🎂"), ["greeting"]);
    assert_eq!(ids("oers@example.org örs"), ["greeting"]);
    assert_eq!(ids("jürgen anna"), Vec::<String>::new());
    assert_eq!(cache.search("grüße", 1).unwrap().len(), 1);
}

/// Builds a writable local calendar with `id` and `title`.
fn calendar_titled(id: &str, title: &str) -> CalendarInfo {
    CalendarInfo {
        id: id.into(),
        source_id: "source-1".into(),
        permissions: crate::model::CalendarPermissions::default(),
        title: title.into(),
        account: String::new(),
        provider: "Local".into(),
        color: "#fff".into(),
        is_writable: true,
        enabled: true,
    }
}

#[test]
fn search_finds_the_events_of_a_calendar_by_its_current_title() {
    let (_dir, cache) = temporary_cache();
    let start: DateTime<Utc> = "2026-08-21T09:00:00Z".parse().unwrap();
    let in_team = event_between(
        "in-team",
        "Standup",
        start,
        start + chrono::Duration::hours(1),
    );
    let elsewhere = Event {
        calendar_id: "cal-2".into(),
        ..event_between(
            "elsewhere",
            "Standup",
            start,
            start + chrono::Duration::hours(2),
        )
    };
    cache
        .save_calendars(&[
            calendar_titled("cal-1", "Team Work"),
            calendar_titled("cal-2", "Home"),
        ])
        .unwrap();
    cache
        .replace_events(
            start,
            start + chrono::Duration::days(1),
            &[in_team, elsewhere],
        )
        .unwrap();
    let ids = |query: &str| {
        cache
            .search(query, 10)
            .unwrap()
            .into_iter()
            .map(|event| event.id)
            .collect::<Vec<_>>()
    };
    assert_eq!(ids("WORK standup"), ["in-team"]);
    assert_eq!(ids("home"), ["elsewhere"]);

    cache
        .save_calendars(&[
            calendar_titled("cal-1", "Büro"),
            calendar_titled("cal-2", "Home"),
        ])
        .unwrap();
    assert_eq!(ids("work"), Vec::<String>::new());
    assert_eq!(ids("büro"), ["in-team"]);
}

#[test]
fn a_v3_row_without_the_calendar_title_in_its_search_text_matches_the_calendar() {
    let (_dir, cache) = temporary_cache();
    cache
        .save_calendars(&[calendar_titled("cal-1", "Work")])
        .unwrap();
    // A v3 release stored title, location, notes and attendees, but no calendar title.
    let row = event("Review");
    Connection::open(cache.path())
        .unwrap()
        .execute(
            "INSERT INTO events(id,calendar_id,title,starts_at,ends_at,search_text,raw_json)
             VALUES(?1,?2,?3,?4,?5,?6,?7)",
            rusqlite::params![
                row.id,
                row.calendar_id,
                row.title,
                row.start.to_rfc3339(),
                row.end.to_rfc3339(),
                "review berlin migration plan ",
                serde_json::to_string(&row).unwrap()
            ],
        )
        .unwrap();

    let cache = Cache::open(cache.path()).unwrap();
    assert_eq!(cache.schema_version().unwrap(), CACHE_SCHEMA_VERSION);
    assert_eq!(cache.search("work review", 10).unwrap().len(), 1);
    assert_eq!(cache.search("plan berlin", 10).unwrap().len(), 1);
}

/// Fills the cache with 200 events with long notes. The WAL stays below the auto-checkpoint.
fn fill_with_large_events(cache: &Cache) -> (DateTime<Utc>, DateTime<Utc>) {
    let start: DateTime<Utc> = "2026-08-01T00:00:00Z".parse().unwrap();
    let end = start + chrono::Duration::days(30);
    let events = (0..200)
        .map(|index| Event {
            notes: "x".repeat(2000),
            ..event_between(
                &format!("event-{index}"),
                "Fixture",
                start + chrono::Duration::hours(index),
                start + chrono::Duration::hours(index + 1),
            )
        })
        .collect::<Vec<_>>();
    cache.replace_events(start, end, &events).unwrap();
    (start, end)
}

/// Gives the size of a file, or zero for a missing file.
fn file_size(path: impl AsRef<Path>) -> u64 {
    std::fs::metadata(path).map_or(0, |metadata| metadata.len())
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

    let wal = file_size(format!("{}-wal", cache.path().display()));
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

    assert_eq!(file_size(format!("{}-wal", cache.path().display())), 0);
    let after = cache.stats().unwrap().bytes;
    assert!(after * 4 < before, "{before} -> {after} bytes");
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

#[test]
fn refresh_removes_a_deleted_zero_length_event_at_the_range_start() {
    let (_dir, cache) = temporary_cache();
    let start: DateTime<Utc> = "2026-08-21T00:00:00Z".parse().unwrap();
    let end = start + chrono::Duration::days(1);
    let marker = event_between("marker", "Meilenstein", start, start);
    cache.replace_events(start, end, &[marker]).unwrap();
    assert_eq!(cache.load_snapshot().unwrap().events.len(), 1);
    cache.replace_events(start, end, &[]).unwrap();
    assert!(cache.load_snapshot().unwrap().events.is_empty());
}

#[test]
fn prune_counts_the_removed_events_and_drops_outside_coverage() {
    let (_dir, cache) = temporary_cache();
    let start: DateTime<Utc> = "2026-08-01T00:00:00Z".parse().unwrap();
    let day = chrono::Duration::days(1);
    let events = (0..5)
        .map(|index| {
            let event_start = start + day * index;
            event_between(
                &format!("event-{index}"),
                "Tag",
                event_start,
                event_start + chrono::Duration::hours(1),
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
    let start: DateTime<Utc> = "2026-08-01T00:00:00Z".parse().unwrap();
    let day = chrono::Duration::days(1);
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
    assert!(cache.load_snapshot().is_err());
    assert!(cache.search("x", 10).is_err());
}

#[test]
fn visibility_change_for_an_unknown_calendar_changes_nothing() {
    let (_dir, cache) = temporary_cache();
    cache.set_calendar_enabled("missing", false).unwrap();
    assert!(cache.load_snapshot().unwrap().calendars.is_empty());
}

#[test]
fn opening_below_a_regular_file_is_an_error_without_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("file");
    std::fs::write(&blocker, "").unwrap();
    assert!(Cache::open_with_recovery(blocker.join("cache.db")).is_err());
    assert!(Cache::open(blocker.join("cache.db")).is_err());
}

#[test]
fn healthy_cache_with_live_companions_opens_and_leaves_no_probe_copies() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    let cache = Cache::open(&path).unwrap();
    cache
        .replace_events(
            "2026-08-21T00:00:00Z".parse().unwrap(),
            "2026-08-22T00:00:00Z".parse().unwrap(),
            &[event("Live")],
        )
        .unwrap();
    // An open connection keeps the -wal and -shm files on disk.
    let holder = Connection::open(&path).unwrap();
    holder
        .query_row("SELECT COUNT(*) FROM events", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap();
    assert!(PathBuf::from(format!("{}-wal", path.display())).exists());
    let (reopened, recovery) = Cache::open_with_recovery(&path).unwrap();
    drop(holder);
    assert_eq!(recovery, None);
    assert_eq!(reopened.load_snapshot().unwrap().events.len(), 1);
    let leftovers = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.contains("recovery-probe"))
        .collect::<Vec<_>>();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn corrupt_cache_without_companions_moves_one_file_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Kalender ü.sqlite3");
    std::fs::write(&path, "kein SQLite 🙈").unwrap();
    let (cache, recovery) = Cache::open_with_recovery(&path).unwrap();
    let recovery = recovery.unwrap();
    assert_eq!(recovery.quarantined_paths.len(), 1);
    assert!(
        recovery.quarantined_paths[0]
            .to_string_lossy()
            .contains("Kalender ü.sqlite3.corrupt.")
    );
    assert_eq!(
        std::fs::read_to_string(&recovery.quarantined_paths[0]).unwrap(),
        "kein SQLite 🙈"
    );
    assert_eq!(cache.stats().unwrap().event_count, 0);
}

#[test]
fn only_sqlite_corruption_messages_count_as_corruption() {
    for text in [
        "file is not a database",
        "Database Disk Image Is Malformed",
        "opening cache: database corruption at page 4",
    ] {
        assert!(
            is_sqlite_corruption(&anyhow::anyhow!(text.to_owned())),
            "{text}"
        );
    }
    for text in ["permission denied", "disk I/O error", "database is locked"] {
        assert!(
            !is_sqlite_corruption(&anyhow::anyhow!(text.to_owned())),
            "{text}"
        );
    }
}

/// Gives the sorted file names in `directory`.
fn file_names(directory: &Path) -> Vec<String> {
    let mut names = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[test]
fn an_unreadable_companion_file_stops_the_open_before_sqlite_reads_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    let wal = PathBuf::from(format!("{}-wal", path.display()));
    std::fs::create_dir(&wal).unwrap();

    let error = Cache::open_with_recovery(&path).unwrap_err();

    assert_eq!(
        format!("{error:#}"),
        format!(
            "preserving cache companion {} before validation: the source path is neither a \
             regular file nor a symlink to a regular file",
            wal.display()
        )
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"not a sqlite database");
    assert_eq!(
        file_names(dir.path()),
        ["cache.sqlite3", "cache.sqlite3-wal"]
    );
}

#[test]
fn a_companion_file_that_sqlite_keeps_moves_aside_with_the_corrupt_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    // A database that is not in WAL mode never opens its `-shm` file, so SQLite keeps it.
    let shm = PathBuf::from(format!("{}-shm", path.display()));
    std::fs::write(&shm, "orphan shm").unwrap();
    let shm_inode = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&shm).unwrap());

    let (cache, recovery) = Cache::open_with_recovery(&path).unwrap();

    cache.health_check().unwrap();
    let quarantined = recovery.unwrap().quarantined_paths;
    let quarantined_names = quarantined
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    let timestamp = quarantined_names[0]
        .strip_prefix("cache.sqlite3.corrupt.")
        .unwrap();
    assert_eq!(
        quarantined_names,
        [
            format!("cache.sqlite3.corrupt.{timestamp}"),
            format!("cache.sqlite3-shm.corrupt.{timestamp}"),
        ]
    );
    assert_eq!(
        std::fs::read(&quarantined[0]).unwrap(),
        b"not a sqlite database"
    );
    assert_eq!(std::fs::read(&quarantined[1]).unwrap(), b"orphan shm");
    // The original file moves, not the probe copy.
    assert_eq!(
        std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&quarantined[1]).unwrap()),
        shm_inode
    );
    // The probe copy goes away. Only the new cache and the quarantine stay.
    assert_eq!(
        file_names(dir.path()),
        [
            "cache.sqlite3".to_owned(),
            format!("cache.sqlite3-shm.corrupt.{timestamp}"),
            format!("cache.sqlite3.corrupt.{timestamp}"),
        ]
    );
}

/// Replaces each temporary companion copy in `directory` with a directory that is not empty.
/// `remove_file` cannot remove it.
fn block_probe_copy_removal(directory: &Path) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let probe = entry.unwrap().path();
        if probe.to_string_lossy().contains("recovery-probe") {
            std::fs::remove_file(&probe).unwrap();
            std::fs::create_dir(&probe).unwrap();
            std::fs::write(probe.join("keep"), "x").unwrap();
        }
    }
}

fn corruption_error() -> anyhow::Error {
    anyhow::anyhow!("file is not a database")
}

#[test]
fn a_probe_copy_that_cannot_go_away_fails_the_open_of_a_healthy_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "stand-in").unwrap();
    std::fs::write(dir.path().join("cache.sqlite3-wal"), "wal").unwrap();

    let result = Cache::open_with_recovery_using(&path, |opened| {
        block_probe_copy_removal(dir.path());
        Ok(Cache {
            path: opened.to_path_buf(),
        })
    });

    let error = result.expect_err("the removal of the copy must fail");
    assert!(
        format!("{error:#}").starts_with("discarding temporary cache backup "),
        "{error:#}"
    );
}

#[test]
fn a_probe_copy_that_cannot_go_away_fails_the_quarantine_of_a_companion() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    std::fs::write(dir.path().join("cache.sqlite3-wal"), "wal").unwrap();

    let result = Cache::open_with_recovery_using(&path, |_| {
        block_probe_copy_removal(dir.path());
        Err(corruption_error())
    });

    let error = result.expect_err("the removal of the copy must fail");
    assert!(
        format!("{error:#}").starts_with("discarding temporary cache backup "),
        "{error:#}"
    );
}

#[test]
fn the_copy_takes_the_place_of_a_companion_that_sqlite_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    let wal = dir.path().join("cache.sqlite3-wal");
    std::fs::write(&wal, "saved wal").unwrap();
    let calls = std::cell::Cell::new(0_u32);

    let (_cache, recovery) = Cache::open_with_recovery_using(&path, |opened| {
        calls.set(calls.get() + 1);
        if calls.get() == 1 {
            // This is what SQLite does with an invalid WAL.
            std::fs::remove_file(&wal).unwrap();
            Err(corruption_error())
        } else {
            Ok(Cache {
                path: opened.to_path_buf(),
            })
        }
    })
    .unwrap();

    let quarantined = recovery.unwrap().quarantined_paths;
    assert_eq!(quarantined.len(), 2);
    let wal_copy = quarantined
        .iter()
        .find(|moved| {
            moved
                .to_string_lossy()
                .contains("cache.sqlite3-wal.corrupt.")
        })
        .expect("the copy of the WAL must be in the quarantine");
    assert_eq!(std::fs::read(wal_copy).unwrap(), b"saved wal");
    assert_eq!(
        file_names(dir.path()).len(),
        2,
        "{:?}",
        file_names(dir.path())
    );
}

#[test]
fn a_database_that_cannot_move_aside_is_an_error() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    let writable = std::fs::metadata(dir.path()).unwrap().permissions();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();

    let result = Cache::open_with_recovery_using(&path, |_| Err(corruption_error()));

    std::fs::set_permissions(dir.path(), writable).unwrap();
    let error = result.expect_err("the rename must fail");
    assert!(
        format!("{error:#}").starts_with("quarantining corrupted cache "),
        "{error:#}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"not a sqlite database");
}

#[test]
fn free_path_counts_up_until_the_name_is_free() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(free_path(dir.path(), "name"), dir.path().join("name"));
    std::fs::write(dir.path().join("name"), "").unwrap();
    assert_eq!(free_path(dir.path(), "name"), dir.path().join("name.1"));
    std::fs::write(dir.path().join("name.1"), "").unwrap();
    assert_eq!(free_path(dir.path(), "name"), dir.path().join("name.2"));
}
