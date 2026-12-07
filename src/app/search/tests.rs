use super::*;
use crate::test_time::{berlin, zoned};
use crate::{
    app::{Clock, WorkerUpdate, Zoom, test_support::open_search},
    backend::CalendarBackend,
    config::Config,
    model::{CalendarInfo, Snapshot},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::civil::date;

#[test]
fn a_date_jump_reads_today_from_the_app_clock() {
    let end_of_year = zoned(&berlin(), date(2026, 12, 31).at(23, 30, 0, 0));
    let app = App::with_clock(
        Config::default(),
        Snapshot::default(),
        Clock::Fixed(end_of_year),
    );
    let today = app.clock.today();
    let date = |year, month, day| Date::new(year, month, day).ok();
    assert_eq!(parse_date_jump_on(" Today ", today), date(2026, 12, 31));
    assert_eq!(parse_date_jump_on("tomorrow", today), date(2027, 1, 1));
    assert_eq!(parse_date_jump_on("yesterday", today), date(2026, 12, 30));
    assert_eq!(parse_date_jump_on("Mar 5", today), date(2027, 3, 5));
    assert_eq!(parse_date_jump_on("05.03.2025", today), date(2025, 3, 5));
    assert_eq!(parse_date_jump_on("2024-02-29", today), date(2024, 2, 29));
    assert_eq!(parse_date_jump_on("übermorgen", today), date(2027, 1, 2));
    assert_eq!(parse_date_jump_on("18.5.", today), date(2027, 5, 18));
    assert_eq!(parse_date_jump_on("5. März", today), date(2027, 3, 5));
    assert_eq!(parse_date_jump_on("friday", today), date(2027, 1, 1));
    assert_eq!(parse_date_jump_on("thursday", today), date(2026, 12, 31));
    assert_eq!(parse_date_jump_on("tomorrow 10:00", today), None);
    assert_eq!(parse_date_jump_on("tomorrow lunch", today), None);
    assert_eq!(parse_date_jump_on("by tomorrow", today), None);
    assert_eq!(parse_date_jump_on("next week", today), None);
    assert_eq!(parse_date_jump_on("9999-12-31", today), None);
    assert_eq!(parse_date_jump_on("1969-12-31", today), None);
    assert_eq!(parse_date_jump_on("2069-12-31", today), date(2069, 12, 31));
}

#[tokio::test]
async fn trusted_all_day_search_and_defaults_never_use_compatibility_start() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let event: Event = serde_json::from_value(serde_json::json!({
        "id": "trusted-search-event",
        "calendarId": "personal",
        "title": "Timezone-safe holiday",
        "start": "2026-09-09T00:00:00Z",
        "end": "2026-09-10T00:00:00Z",
        "allDay": true,
        "allDayStartDate": "2026-09-10",
        "allDayEndDateExclusive": "2026-09-11",
    }))
    .unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars,
            events: vec![event],
            ..Snapshot::default()
        },
    );
    open_search(&mut app, "holiday");
    app.handle_search(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        app.active_date,
        date(2026, 9, 10),
        "search navigation must use the trusted floating start date"
    );
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some("trusted-search-event")
    );
    let _ = app.zoom_to(Zoom::Month);
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some("trusted-search-event"),
        "search activation must retain the same occurrence across a view switch"
    );

    app.zoom = Zoom::Days(1);
    app.active_date = date(2026, 9, 10);
    assert_eq!(app.suggested_start_minute(), 9 * 60);
}

#[test]
fn parses_deterministic_search_filters_with_quotes() {
    let query = SearchQuery::parse(
        "/calendar:calendar-work /attendee:\"Ada Lovelace\" /recurring:true /all-day:false /from:2026-09-01 /to:2026-09-30 /location:Munich migration",
    );
    assert_eq!(query.calendar.as_deref(), Some("calendar-work"));
    assert_eq!(query.location.as_deref(), Some("munich"));
    assert_eq!(query.attendee.as_deref(), Some("ada lovelace"));
    assert_eq!(query.recurring, Some(true));
    assert_eq!(query.all_day, Some(false));
    assert_eq!(query.from.unwrap().to_string(), "2026-09-01");
    assert_eq!(query.to.unwrap().to_string(), "2026-09-30");
    assert_eq!(query.terms, ["migration"]);
}

#[test]
fn date_filters_ignore_the_case_of_their_name() {
    let query = SearchQuery::parse("/From:2026-09-01 /TO:2026-09-30 dentist");
    assert_eq!(query.from.unwrap().to_string(), "2026-09-01");
    assert_eq!(query.to.unwrap().to_string(), "2026-09-30");
    assert_eq!(query.terms, ["dentist"]);
}

#[tokio::test]
async fn offline_search_filters_and_ranks_cached_events_deterministically() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let event = |id: &str,
                 calendar_id: &str,
                 title: &str,
                 start: &str,
                 notes: &str,
                 location: &str,
                 all_day: bool,
                 recurring: bool| {
        let mut value = serde_json::json!({
            "id": id, "calendarId": calendar_id, "title": title,
            "start": start, "end": "2026-09-10T11:00:00Z",
            "allDay": all_day, "notes": notes, "location": location,
            "hasRecurrence": recurring,
            "attendees": [{"name": "Ada Lovelace", "email": "ada@example.test"}],
        });
        if all_day {
            value["allDayStartDate"] = serde_json::json!("2026-09-10");
            value["allDayEndDateExclusive"] = serde_json::json!("2026-09-13");
        }
        serde_json::from_value::<Event>(value).unwrap()
    };
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars,
            events: vec![
                event(
                    "contains",
                    "work",
                    "Planning notes",
                    "2026-09-10T12:00:00Z",
                    "Unicode CAFÉ",
                    "München",
                    false,
                    false,
                ),
                event(
                    "exact",
                    "work",
                    "Planning",
                    "2026-09-10T09:00:00Z",
                    "",
                    "Berlin",
                    false,
                    true,
                ),
                event(
                    "all-day",
                    "personal",
                    "Holiday",
                    "2026-09-09T00:00:00Z",
                    "",
                    "",
                    true,
                    true,
                ),
            ],
            ..Snapshot::default()
        },
    );
    app.active_date = date(2026, 9, 10);

    open_search(&mut app, "planning");
    assert_eq!(
        app.search_results()
            .iter()
            .map(|event| event.id.as_str())
            .collect::<Vec<_>>(),
        ["exact", "contains"]
    );
    open_search(&mut app, "café");
    assert_eq!(app.search_results()[0].id, "contains");
    open_search(&mut app, "münchen");
    assert_eq!(app.search_results()[0].id, "contains");
    open_search(&mut app, "/attendee:ada");
    assert_eq!(app.search_results().len(), 3);
    open_search(&mut app, "/calendar:work /recurring:true");
    assert_eq!(app.search_results()[0].id, "exact");
    open_search(&mut app, "/all-day:true /from:2026-09-12 /to:2026-09-12");
    assert_eq!(app.search_results()[0].id, "all-day");
    open_search(&mut app, "/all-day:false /from:2026-09-10 /to:2026-09-10");
    assert_eq!(app.search_results().len(), 2);
    open_search(&mut app, "");
    assert!(app.search_results().is_empty());
    open_search(&mut app, "missing");
    assert!(app.search_results().is_empty());
}

#[test]
fn trusted_all_day_search_filters_use_date_coverage_not_legacy_start() {
    let event: Event = serde_json::from_value(serde_json::json!({
        "id": "all-day-search",
        "calendarId": "personal",
        "title": "Trip",
        "start": "2026-09-09T22:00:00Z",
        "end": "2026-09-12T22:00:00Z",
        "allDay": true,
        "allDayStartDate": "2026-09-10",
        "allDayEndDateExclusive": "2026-09-13",
        "hasRecurrence": true,
        "recurrence": [{"frequency": "weekly", "interval": 1}],
    }))
    .unwrap();
    let date = |day| date(2026, 9, day);
    assert!(event_matches_search_dates(
        &event,
        Some(date(10)),
        Some(date(12)),
        event.display_start_date_in(&TimeZone::UTC),
    ));
    assert!(event_matches_search_dates(
        &event,
        Some(date(12)),
        Some(date(12)),
        event.display_start_date_in(&TimeZone::UTC),
    ));
    assert!(!event_matches_search_dates(
        &event,
        Some(date(13)),
        Some(date(13)),
        event.display_start_date_in(&TimeZone::UTC),
    ));
    assert!(event.has_recurrence);
}

#[tokio::test]
async fn the_calendar_filter_matches_an_uppercase_id_and_the_calendar_title() {
    let backend = crate::backend::MockBackend::seeded();
    let mut calendar = backend.calendars().await.unwrap().remove(0);
    calendar.id = "8F3A2C1E-UPPER-CASE".into();
    calendar.title = "Team Work".into();
    let event: Event = serde_json::from_value(serde_json::json!({
        "id": "filtered",
        "calendarId": "8F3A2C1E-UPPER-CASE",
        "title": "Planning",
        "start": "2026-09-10T09:00:00Z",
        "end": "2026-09-10T10:00:00Z",
    }))
    .unwrap();
    let app = App::new(
        Config::default(),
        Snapshot {
            calendars: vec![calendar],
            events: vec![event],
            ..Snapshot::default()
        },
    );
    for query in [
        "/calendar:8F3A2C1E-UPPER-CASE",
        "/calendar:8f3a2c1e-upper-case",
        "/calendar:\"Team Work\"",
        "/calendar:\"team work\" planning",
    ] {
        assert_eq!(app.search_results_for(query).len(), 1, "{query}");
    }
    assert!(app.search_results_for("/calendar:other").is_empty());
}

#[tokio::test]
async fn a_term_matches_the_current_calendar_title_after_a_rename() {
    let backend = crate::backend::MockBackend::seeded();
    let mut calendar = backend.calendars().await.unwrap().remove(0);
    calendar.id = "team".into();
    calendar.title = "Team Work".into();
    let event: Event = serde_json::from_value(serde_json::json!({
        "id": "standup",
        "calendarId": "team",
        "title": "Standup",
        "start": "2026-09-10T09:00:00Z",
        "end": "2026-09-10T10:00:00Z",
    }))
    .unwrap();
    let snapshot = |calendar: CalendarInfo| Snapshot {
        calendars: vec![calendar],
        events: vec![event.clone()],
        ..Snapshot::default()
    };
    let mut app = App::new(Config::default(), snapshot(calendar.clone()));
    let ids = |app: &App, query: &str| {
        app.search_results_for(query)
            .into_iter()
            .map(|event| event.id.clone())
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&app, "WORK standup"), ["standup"]);

    calendar.title = "Büro".into();
    app.apply_update(WorkerUpdate::Snapshot(snapshot(calendar)));
    assert_eq!(ids(&app, "work"), Vec::<String>::new());
    assert_eq!(ids(&app, "büro"), ["standup"]);
}

#[tokio::test]
async fn a_new_snapshot_refreshes_the_results_of_the_open_search() {
    let (mut app, _backend) = crate::app::test_support::app_with_mock_events().await;
    open_search(&mut app, "a");
    assert!(!app.search_results().is_empty());
    app.apply_snapshot(Snapshot::default());
    assert!(app.search_results().is_empty());
}

#[tokio::test]
async fn typing_in_the_search_refreshes_the_results() {
    let (mut app, _backend) = crate::app::test_support::app_with_mock_events().await;
    open_search(&mut app, "");
    app.handle_search(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
    assert_eq!(
        app.search_results().len(),
        app.search_results_for("a").len()
    );
    assert!(!app.search_results().is_empty());
}

#[tokio::test]
async fn a_search_below_another_overlay_refreshes_with_a_new_snapshot() {
    let (mut app, _backend) = crate::app::test_support::app_with_mock_events().await;
    open_search(&mut app, "a");
    app.enter_modal(Modal::Help { scroll: 0 });
    let mut snapshot = app.snapshot.clone();
    snapshot.events.reverse();
    snapshot.events.truncate(snapshot.events.len() - 1);
    app.apply_snapshot(snapshot);
    app.leave_modal();
    let expected = app
        .search_results_for("a")
        .iter()
        .map(|event| event.id.clone())
        .collect::<Vec<_>>();
    let shown = app
        .search_results()
        .iter()
        .map(|event| event.id.clone())
        .collect::<Vec<_>>();
    assert!(!expected.is_empty());
    assert_eq!(shown, expected);
}

#[tokio::test]
async fn a_shorter_result_list_keeps_the_selected_row_valid() {
    let (mut app, _backend) = crate::app::test_support::app_with_mock_events().await;
    open_search(&mut app, "a");
    let count = app.search_results().len();
    assert!(count > 1);
    for _ in 0..count {
        app.handle_search(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    let mut snapshot = app.snapshot.clone();
    let kept = app.search_results()[0].id.clone();
    snapshot.events.retain(|event| event.id == kept);
    app.apply_snapshot(snapshot);
    assert_eq!(app.search_results().len(), 1);
    app.handle_search(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(!matches!(app.modal(), Some(Modal::Search(_))));
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some(kept.as_str())
    );
}

#[tokio::test]
async fn a_removed_match_above_the_selected_row_keeps_the_selected_event() {
    let (mut app, _backend) = crate::app::test_support::app_with_mock_events().await;
    open_search(&mut app, "a");
    assert!(app.search_results().len() >= 3);
    for _ in 0..2 {
        app.handle_search(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    let results = app.search_results();
    let first = results[0].id.clone();
    let selected = results[2].id.clone();
    let mut snapshot = app.snapshot.clone();
    snapshot.events.retain(|event| event.id != first);
    app.apply_snapshot(snapshot);
    let Some(Modal::Search(search)) = app.modal() else {
        panic!("the search must stay open");
    };
    let shown = app.resolve_search_results(search)[search.selected]
        .id
        .clone();
    assert_eq!(shown, selected);
}

#[tokio::test]
async fn a_removed_selected_event_leaves_the_clamped_row() {
    let (mut app, _backend) = crate::app::test_support::app_with_mock_events().await;
    open_search(&mut app, "a");
    for _ in 0..2 {
        app.handle_search(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE));
    }
    let selected = app.search_results()[2].id.clone();
    let mut snapshot = app.snapshot.clone();
    snapshot.events.retain(|event| event.id != selected);
    app.apply_snapshot(snapshot);
    let Some(Modal::Search(search)) = app.modal() else {
        panic!("the search must stay open");
    };
    let count = app.resolve_search_results(search).len();
    assert!(count > 0);
    assert_eq!(search.selected, 2.min(count - 1));
}

#[tokio::test]
async fn a_query_edit_selects_the_first_row_of_the_new_ranking() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let event = |id: &str, title: &str, day: i8| -> Event {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "calendarId": "personal",
            "title": title,
            "start": format!("2026-09-{day:02}T10:00:00Z"),
            "end": format!("2026-09-{day:02}T11:00:00Z"),
        }))
        .unwrap()
    };
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars,
            events: vec![event("far", "Lunch", 15), event("near", "Lunch break", 10)],
            ..Snapshot::default()
        },
    );
    app.active_date = date(2026, 9, 10);
    open_search(&mut app, "lu");
    assert_eq!(app.search_results()[0].id, "near");
    for character in "nch".chars() {
        app.handle_search(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE));
    }
    let Some(Modal::Search(search)) = app.modal() else {
        panic!("the search must stay open");
    };
    assert_eq!(search.selected, 0);
    assert_eq!(app.resolve_search_results(search)[0].id, "far");
}

#[tokio::test]
async fn backspace_in_the_search_refreshes_the_results() {
    let (mut app, _backend) = crate::app::test_support::app_with_mock_events().await;
    open_search(&mut app, "");
    let key = |code| KeyEvent::new(code, KeyModifiers::NONE);
    for character in "gym".chars() {
        app.handle_search(key(KeyCode::Char(character)));
    }
    let matches = app.search_results().len();
    assert!(matches > 0);
    app.handle_search(key(KeyCode::Char('q')));
    assert!(app.search_results().is_empty());
    app.handle_search(key(KeyCode::Backspace));
    assert_eq!(app.search_results().len(), matches);
}

#[test]
fn a_filter_value_other_than_true_or_false_gives_no_filter() {
    assert_eq!(parse_search_bool("true"), Some(true));
    assert_eq!(parse_search_bool("false"), Some(false));
    assert_eq!(parse_search_bool("maybe"), None);
}

#[tokio::test]
async fn the_search_results_are_empty_without_an_open_search() {
    let (mut app, _) = crate::app::test_support::app_with_mock_events().await;
    assert!(app.search_results().is_empty());
    app.enter_modal(Modal::Help { scroll: 0 });
    assert!(app.search_results().is_empty());
}

#[test]
fn a_trusted_all_day_event_matches_an_open_ended_date_filter_by_its_date_coverage() {
    // The trip covers 10, 11 and 12 September.
    let event: Event = serde_json::from_value(serde_json::json!({
        "id": "all-day-search",
        "calendarId": "personal",
        "title": "Trip",
        "start": "2026-09-09T22:00:00Z",
        "end": "2026-09-12T22:00:00Z",
        "allDay": true,
        "allDayStartDate": "2026-09-10",
        "allDayEndDateExclusive": "2026-09-13",
    }))
    .unwrap();
    let date = |day| date(2026, 9, day);
    let legacy_start = event.display_start_date_in(&TimeZone::UTC);
    assert!(event_matches_search_dates(
        &event,
        Some(date(12)),
        None,
        legacy_start
    ));
    assert!(!event_matches_search_dates(
        &event,
        Some(date(13)),
        None,
        legacy_start
    ));
    assert!(event_matches_search_dates(
        &event,
        None,
        Some(date(10)),
        legacy_start
    ));
    assert!(!event_matches_search_dates(
        &event,
        None,
        Some(date(9)),
        legacy_start
    ));
}
