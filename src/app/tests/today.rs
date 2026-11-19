use super::*;

#[test]
fn a_fixed_clock_sets_the_start_date_and_the_today_key() {
    let date = NaiveDate::from_ymd_opt(2026, 1, 14).unwrap();
    let instant = chrono_tz::Europe::Berlin
        .from_local_datetime(&date.and_hms_opt(10, 30, 0).unwrap())
        .single()
        .unwrap();
    let mut app = App::with_clock(
        Config::default(),
        Snapshot::default(),
        Clock::Fixed(instant),
    );
    assert_eq!(app.active_date, date);
    assert_eq!(app.clock.zoned_now(), instant);
    app.active_date = date + Duration::days(40);
    app.handle_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE));
    assert_eq!(app.active_date, date);
    assert_eq!(Clock::default(), Clock::System);
}

#[tokio::test]
async fn a_fixed_clock_in_a_named_zone_controls_today_the_event_days_and_a_new_form() {
    // 12:00 UTC is 02:00 on 1 November in Kiritimati (UTC+14) and 01:00 on 31 October in
    // Pago Pago (UTC-11). At most one of the two zones is the zone of the machine.
    let instant = Utc.with_ymd_and_hms(2026, 10, 31, 12, 0, 0).unwrap();
    let date = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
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
            chrono_tz::Pacific::Kiritimati,
            date(11, 1),
            [date(10, 31), date(11, 1)],
        ),
        (
            chrono_tz::Pacific::Pago_Pago,
            date(10, 31),
            [date(10, 30), date(10, 31)],
        ),
    ];
    for (zone, today, event_days) in cases {
        let snapshot = Snapshot {
            calendars: calendars.clone(),
            events: vec![event.clone()],
            ..Snapshot::default()
        };
        let mut app = App::with_clock(
            Config::default(),
            snapshot,
            Clock::Fixed(instant.with_timezone(&zone)),
        );
        assert_eq!(app.clock.today(), today, "{zone}");
        assert_eq!(app.active_date, today, "{zone}");
        let zone_of_app = app.clock.zone();
        let shown_on = |day| event.occurs_on_in(&zone_of_app, day);
        assert!(!shown_on(event_days[0] - Duration::days(1)), "{zone}");
        assert!(shown_on(event_days[0]) && shown_on(event_days[1]), "{zone}");
        assert!(!shown_on(event_days[1] + Duration::days(1)), "{zone}");
        assert_eq!(app.month_cell_events(event_days[1]).len(), 1, "{zone}");

        // The form takes its start from `suggested_start_minute` and its zone name from the
        // draft of `EventDraft::new_in`. The model test
        // `draft_today_starts_at_the_next_hour_after_the_given_instant` covers the `now` argument.
        app.begin_new_form();
        let clock = app.clock;
        let form = app.event_form_mut().unwrap();
        form.title = "Draft".into();
        assert_eq!(form.time_zone.text(), zone.name(), "{zone}");
        let (draft, _, _) = form.to_draft(&calendars, clock).unwrap();
        let (start, _) = draft.time.as_timed_range().unwrap();
        assert_eq!(
            start, instant,
            "{zone}: a new form starts at the current hour"
        );
    }
}

#[tokio::test]
async fn agenda_today_key_clears_future_focus_and_releases_anchor_on_navigation() {
    let (mut app, _) = app_with_mock_events().await;
    let today = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    let mut future = app.snapshot.events[0].clone();
    future.all_day = false;
    future.start = local_midnight_in(&ClockZone::Machine, today + Duration::days(20));
    future.end = future.start + Duration::hours(1);
    app.snapshot.events = vec![future];
    app.zoom = Zoom::Agenda;
    for initial in [today - Duration::days(30), today + Duration::days(19)] {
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
    on_today.start = local_midnight_in(&ClockZone::Machine, today) + Duration::hours(9);
    on_today.end = on_today.start + Duration::hours(1);
    app.snapshot.events.push(on_today);
    app.handle_key_at(key('j'), today);
    assert_eq!(app.agenda_anchor, AgendaAnchor::Selection);
    assert!(app.selected_event_ref().is_some());
}

#[tokio::test]
async fn t_is_the_only_today_shortcut_and_preserves_only_representable_identity() {
    let (mut app, _) = app_with_mock_events().await;
    let today = NaiveDate::from_ymd_opt(2026, 9, 28).unwrap();
    let historical = today - Duration::days(40);
    let mut past = app.snapshot.events[0].clone();
    past.id = "past".into();
    past.all_day = false;
    past.start = local_midnight_in(&ClockZone::Machine, historical);
    past.end = local_midnight_in(&ClockZone::Machine, historical + Duration::days(1));
    let mut ongoing = past.clone();
    ongoing.id = "ongoing".into();
    ongoing.end = local_midnight_in(&ClockZone::Machine, today + Duration::days(2));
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
