use super::*;
use crate::model::instant;
use jiff::SignedDuration;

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
    let start: Timestamp = "2026-08-21T09:00:00Z".parse().unwrap();
    let mut greeting = event_between(
        "greeting",
        "Grüße an JÜRGEN 🎂",
        start,
        start + SignedDuration::from_hours(1),
    );
    greeting.attendees = vec![crate::model::Attendee {
        name: "Örs".into(),
        email: "Oers@Example.org".into(),
        ..crate::model::Attendee::default()
    }];
    let other = event_between(
        "other",
        "Grüße an Anna",
        start + SignedDuration::from_hours(2),
        start + SignedDuration::from_hours(3),
    );
    cache
        .replace_events(
            start,
            start + SignedDuration::from_hours(24),
            &[greeting, other],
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
    assert_eq!(ids("GRÜSSE"), Vec::<String>::new());
    assert_eq!(ids("grüße"), ["greeting", "other"]);
    assert_eq!(ids("jürgen 🎂"), ["greeting"]);
    assert_eq!(ids("oers@example.org örs"), ["greeting"]);
    assert_eq!(ids("jürgen anna"), Vec::<String>::new());
    assert_eq!(cache.search("grüße", 1).unwrap().len(), 1);
}

#[test]
fn search_finds_the_events_of_a_calendar_by_its_current_title() {
    let (_dir, cache) = temporary_cache();
    let start: Timestamp = "2026-08-21T09:00:00Z".parse().unwrap();
    let in_team = event_between(
        "in-team",
        "Standup",
        start,
        start + SignedDuration::from_hours(1),
    );
    let elsewhere = Event {
        calendar_id: "cal-2".into(),
        ..event_between(
            "elsewhere",
            "Standup",
            start,
            start + SignedDuration::from_hours(2),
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
            start + SignedDuration::from_hours(24),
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
                instant::rfc3339(row.start),
                instant::rfc3339(row.end),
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
