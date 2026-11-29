use super::*;
use crate::test_time::zoned;
use crate::test_time::{berlin, utc};
use jiff::{SignedDuration, ToSpan as _, civil::date, tz::TimeZone};

#[test]
fn a_fixed_clock_sets_the_start_date_and_the_today_key() {
    let date = date(2026, 1, 14);
    let instant = zoned(&berlin(), date.at(10, 30, 0, 0));
    let mut app = App::with_clock(
        Config::default(),
        Snapshot::default(),
        Clock::Fixed(instant.clone()),
    );
    assert_eq!(app.active_date, date);
    assert_eq!(app.clock.zoned_now(), instant);
    app.active_date = date + 40.days();
    app.handle_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE));
    assert_eq!(app.active_date, date);
    assert_eq!(Clock::default(), Clock::System);
}

#[tokio::test]
async fn the_mock_event_fixture_runs_on_a_fixed_day_and_clock() {
    let (app, _) = app_with_mock_events().await;
    let mock_day = test_support::MOCK_DAY;
    assert_eq!(app.clock.today(), mock_day);
    assert_eq!(app.active_date, mock_day);
    assert_eq!(app.clock.zoned_now().hour(), 12);
    assert!(
        app.clock.monotonic().is_none(),
        "the system clock gives an instant"
    );
    assert_eq!(
        app.snapshot.updated_at,
        Some(app.clock.zoned_now().timestamp()),
        "the snapshot is fresh at the fixed clock"
    );
    let review = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap();
    assert_eq!(
        review.start.to_zoned_datetime(app.clock.zone()).date(),
        mock_day
    );
}

#[tokio::test]
async fn a_fixed_clock_in_a_named_zone_controls_today_the_event_days_and_a_new_form() {
    // 12:00 UTC is 02:00 on 1 November in Kiritimati (UTC+14) and 01:00 on 31 October in
    // Pago Pago (UTC-11). At most one of the two zones is the zone of the machine.
    let instant = utc(2026, 10, 31, 12, 0, 0);
    let date = |month, day| date(2026, month, day);
    // 09:30 to 11:30 UTC crosses midnight in both zones, on other dates in each zone.
    let event: Event = serde_json::from_value(serde_json::json!({
        "id": "late-call",
        "calendarId": "work",
        "title": "Late call",
        "start": "2026-10-31T09:30:00Z",
        "end": "2026-10-31T11:30:00Z",
        "allDay": false,
    }))
    .unwrap();
    let mut calendars = crate::backend::MockBackend::seeded()
        .calendars()
        .await
        .unwrap();
    for calendar in &mut calendars {
        calendar.enabled = true;
    }
    let cases = [
        (
            TimeZone::get("Pacific/Kiritimati").unwrap(),
            date(11, 1),
            [date(10, 31), date(11, 1)],
        ),
        (
            TimeZone::get("Pacific/Pago_Pago").unwrap(),
            date(10, 31),
            [date(10, 30), date(10, 31)],
        ),
    ];
    for (zone, today, event_days) in cases {
        let name = zone.iana_name().unwrap().to_owned();
        let snapshot = Snapshot {
            calendars: calendars.clone(),
            events: vec![event.clone()],
            ..Snapshot::default()
        };
        let mut app = App::with_clock(
            Config::default(),
            snapshot,
            Clock::Fixed(instant.to_zoned_datetime(zone)),
        );
        assert_eq!(app.clock.today(), today, "{name}");
        assert_eq!(app.active_date, today, "{name}");
        let zone_of_app = app.clock.zone();
        let shown_on = |day| event.occurs_on_in(&zone_of_app, day);
        assert!(!shown_on(event_days[0] - 1.day()), "{name}");
        assert!(shown_on(event_days[0]) && shown_on(event_days[1]), "{name}");
        assert!(!shown_on(event_days[1] + 1.day()), "{name}");
        assert_eq!(app.month_cell_events(event_days[1]).len(), 1, "{name}");

        // The form takes its start from `suggested_start_minute` and its zone name from the
        // draft of `EventDraft::new_in`. The model test
        // `draft_today_starts_at_the_next_hour_after_the_given_instant` covers the `now` argument.
        app.begin_new_form();
        let clock = app.clock.clone();
        let form = app.event_form_mut().unwrap();
        form.title = "Draft".into();
        assert_eq!(form.time_zone.text(), name, "{name}");
        let (draft, _, _) = form.to_draft(&calendars, &clock).unwrap();
        let (start, _) = draft.time.as_timed_range().unwrap();
        assert_eq!(
            start, instant,
            "{name}: a new form starts at the current hour"
        );
    }
}

#[tokio::test]
async fn agenda_today_key_clears_future_focus_and_releases_anchor_on_navigation() {
    let (mut app, _) = app_with_mock_events().await;
    let today = date(2026, 10, 1);
    let mut future = app.snapshot.events[0].clone();
    future.all_day = false;
    future.start = local_midnight_in(&app.clock.zone(), today + 20.days());
    future.end = future.start + SignedDuration::from_hours(1);
    app.snapshot.events = vec![future];
    app.zoom = Zoom::Agenda;
    for initial in [today - 30.days(), today + 19.days()] {
        app.active_date = initial;
        app.selected_event = 0;
        assert!(matches!(
            app.handle_key_at(key('t'), today),
            Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
        ));
        assert_eq!(app.active_date, today);
        assert_eq!(app.view_date_range().0, today);
        assert!(app.selected_event_ref().is_none());
        assert_eq!(app.agenda_anchor, AgendaAnchor::Today);
    }
    // The one-day Agenda selects only an event of today.
    let mut on_today = app.snapshot.events[0].clone();
    on_today.id = "today".into();
    on_today.start = local_midnight_in(&app.clock.zone(), today) + SignedDuration::from_hours(9);
    on_today.end = on_today.start + SignedDuration::from_hours(1);
    app.snapshot.events.push(on_today);
    app.handle_key_at(key('j'), today);
    assert_eq!(app.agenda_anchor, AgendaAnchor::Selection);
    assert!(app.selected_event_ref().is_some());
}

#[tokio::test]
async fn t_is_the_only_today_shortcut_and_preserves_only_representable_identity() {
    let (mut app, _) = app_with_mock_events().await;
    let today = date(2026, 9, 28);
    let historical = today - 40.days();
    let mut past = app.snapshot.events[0].clone();
    past.id = "past".into();
    past.all_day = false;
    past.start = local_midnight_in(&app.clock.zone(), historical);
    past.end = local_midnight_in(
        &app.clock.zone(),
        historical + SignedDuration::from_hours(24),
    );
    let mut ongoing = past.clone();
    ongoing.id = "ongoing".into();
    ongoing.end = local_midnight_in(&app.clock.zone(), today + 2.days());
    app.snapshot.events = vec![past, ongoing];
    for view in [Zoom::Days(1), Zoom::Days(7), Zoom::Month, Zoom::Agenda] {
        app.zoom = view;
        app.active_date = historical;
        app.clear_event_selection();
        assert!(matches!(
            app.handle_key_at(key('t'), today),
            Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
        ));
        assert_eq!(app.active_date, today);
    }

    for view in [Zoom::Days(1), Zoom::Days(7), Zoom::Month, Zoom::Agenda] {
        for id in ["ongoing", "past"] {
            app.zoom = view;
            app.active_date = historical;
            assert!(app.select_visible_event_id(id));
            assert!(matches!(
                app.handle_key_at(key('t'), today),
                Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
            ));
            assert_eq!(app.active_date, today);
            assert_eq!(
                app.selected_event_ref().map(|event| event.id.as_str()),
                (id == "ongoing").then_some("ongoing"),
                "{view:?} must restore only the same representable event"
            );
        }
    }

    for view in [Zoom::Days(1), Zoom::Days(7), Zoom::Month, Zoom::Agenda] {
        app.zoom = view;
        app.active_date = historical;
        assert!(app.handle_key_at(key('.'), today).is_none());
        assert_eq!(app.active_date, historical);
    }

    open_search(&mut app, "");
    assert!(app.handle_key_at(key('t'), today).is_none());
    assert_eq!(app.query_list().unwrap().query.text(), "t");
    assert_eq!(app.active_date, historical);

    app.reset_modals_to(Modal::InsertLine(tuilibr::text_field::TextField::default()));
    assert!(app.handle_key_at(key('t'), today).is_none());
    assert_eq!(app.input_line(), Some("t"));
    assert_eq!(app.active_date, historical);
}
