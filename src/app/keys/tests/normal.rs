use super::*;

#[tokio::test]
async fn release_key_does_nothing() {
    let (mut app, _) = app_with_mock_events().await;
    let mut release = key('q');
    release.kind = KeyEventKind::Release;
    assert!(app.handle_key(release).is_none());
    assert!(!app.should_quit);
}

#[tokio::test]
async fn esc_cancels_drag_session() {
    let (mut app, _) = app_with_mock_events().await;
    app.selected_event = 0;
    let event_id = app.selected_event_ref().unwrap().id.clone();
    assert!(app.start_drag_session(
        event_id.clone(),
        CalendarHitTarget::ExistingEvent { event_id },
    ));
    assert!(app.drag_session.event_id.is_some());

    let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.handle_key(esc).is_none());

    assert!(app.drag_session.event_id.is_none());
}

#[tokio::test]
async fn ctrl_c_quits_the_application() {
    let (mut app, _) = app_with_mock_events().await;
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert!(app.handle_key(ctrl_c).is_none());
    assert!(app.should_quit);
}

#[tokio::test]
async fn g_prefix_goes_to_today_and_the_old_view_letters_change_no_zoom() {
    let mut app = app_on_fixed_day().await;
    app.active_date = FIXED_DAY + Duration::days(10);

    app.handle_key(key('g'));
    assert_eq!(app.pending_prefix, Some(KeyPrefix::G));
    assert!(matches!(
        app.handle_key(key('g')),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, FIXED_DAY);
    assert_eq!(app.pending_prefix, None);

    // `gd`, `gw`, `gm` and `ga` are no commands. The letter only ends the prefix.
    let zoom = app.zoom;
    for character in ['w', 'm', 'a', 'd'] {
        app.handle_key(key('g'));
        assert!(
            matches!(
                app.handle_key(key(character)),
                Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
            ),
            "g {character} must only end the prefix"
        );
        assert_eq!(app.zoom, zoom, "g {character} must keep the zoom");
        assert_eq!(app.mode(), Mode::Normal, "g {character} must open nothing");
    }

    // An unknown second key ends the prefix. It does not run its own normal-mode action.
    app.handle_key(key('g'));
    assert!(matches!(
        app.handle_key(key('q')),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert!(!app.should_quit);
    assert_eq!(app.pending_prefix, None);
    assert_eq!(app.zoom, Zoom::Days(1));

    app.handle_key(key('g'));
    assert!(app.handle_key(key('c')).is_none());
    assert_eq!(app.mode(), Mode::CalendarManager);
}

#[tokio::test]
async fn brackets_focus_and_cycle_sidebar_calendars() {
    let mut empty = App::new(Config::default(), Snapshot::default());
    for character in ['[', ']'] {
        empty.handle_key(key(character));
        assert!(!empty.sidebar_visible, "{character} needs a calendar");
        assert_eq!(empty.mode(), Mode::Normal);
    }

    let mut app = app_on_fixed_day().await;
    let last = app.snapshot.calendars.len() - 1;
    assert!(last >= 2, "the test needs three calendars");

    app.handle_key(key('['));
    assert!(app.sidebar_visible);
    assert_eq!(app.mode(), Mode::Calendars);
    assert_eq!(app.selected_calendar, 0);

    for expected in [1, 2] {
        app.close_all_modals();
        app.handle_key(key(']'));
        assert_eq!(app.mode(), Mode::Calendars);
        assert_eq!(app.selected_calendar, expected);
    }

    app.selected_calendar = last;
    app.close_all_modals();
    app.handle_key(key(']'));
    assert_eq!(app.selected_calendar, last, "] stops at the last calendar");

    app.close_all_modals();
    app.handle_key(key('['));
    assert_eq!(app.selected_calendar, last - 1);
}

#[tokio::test]
async fn the_date_keys_of_each_zoom_level_move_the_active_date() {
    let mut app = app_on_fixed_day().await;
    let press = |code| KeyEvent::new(code, KeyModifiers::NONE);
    let cases = [
        (Zoom::Days(1), key('l'), 1),
        (Zoom::Days(1), key('h'), -1),
        (Zoom::Days(1), press(KeyCode::Right), 1),
        (Zoom::Days(1), press(KeyCode::Left), -1),
        (Zoom::Days(1), key('L'), 1),
        (Zoom::Days(1), key('H'), -1),
        (Zoom::Agenda, key('l'), 1),
        (Zoom::Agenda, key('L'), 1),
        (Zoom::Agenda, key('H'), -1),
        (Zoom::Days(3), key('L'), 3),
        (Zoom::Days(7), key('L'), 7),
        (Zoom::Days(7), key('H'), -7),
        (Zoom::Days(13), key('L'), 13),
        (Zoom::Fortnight, key('L'), 14),
        (Zoom::Fortnight, key('H'), -14),
        (Zoom::Fortnight, key('h'), -1),
        (Zoom::Fortnight, key('j'), 7),
        (Zoom::Fortnight, key('k'), -7),
        (Zoom::Month, key('j'), 7),
        (Zoom::Month, key('k'), -7),
        (Zoom::Month, press(KeyCode::Down), 7),
        (Zoom::Month, press(KeyCode::Up), -7),
        (Zoom::Year, key('l'), 1),
        (Zoom::Year, key('j'), 7),
        (Zoom::Year, press(KeyCode::Up), -7),
    ];
    for (view, pressed, days) in cases {
        app.zoom = view;
        app.active_date = FIXED_DAY;
        assert!(
            matches!(
                app.handle_key(pressed),
                Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
            ),
            "{view:?} {pressed:?} must load the new range"
        );
        assert_eq!(
            app.active_date,
            FIXED_DAY + Duration::days(days),
            "{view:?} {pressed:?}"
        );
    }

    app.zoom = Zoom::Days(1);
    app.active_date = FIXED_DAY;
    let start_minute = app.timeline_start_minute;
    app.handle_key(press(KeyCode::PageDown));
    assert_eq!(app.timeline_start_minute, start_minute + 120);
    app.handle_key(press(KeyCode::PageUp));
    assert_eq!(app.timeline_start_minute, start_minute);
}

#[tokio::test]
async fn selection_keys_move_the_event_selection_in_the_agenda() {
    let mut app = app_on_fixed_day().await;
    app.zoom = Zoom::Agenda;
    app.selected_event = 0;
    assert!(
        app.visible_events().len() >= 3,
        "the test needs three events"
    );
    let press = |code| KeyEvent::new(code, KeyModifiers::NONE);

    for (pressed, selected) in [
        (press(KeyCode::Down), 1),
        (key('j'), 2),
        (press(KeyCode::Up), 1),
        (key('k'), 0),
    ] {
        assert!(app.handle_key(pressed).is_none(), "{pressed:?}");
        assert_eq!(app.selected_event, selected, "{pressed:?}");
        assert_eq!(app.active_date, FIXED_DAY, "{pressed:?} keeps the date");
    }
}

#[tokio::test]
async fn all_day_events_come_first_in_the_selection_order_of_a_day() {
    let mut app = app_on_fixed_day().await;
    app.zoom = Zoom::Agenda;
    let (day_start, _) = app.view_range();
    // A timed event from the day before sorts by start before the all-day event, without the rule.
    app.snapshot.events[0].start = day_start - Duration::hours(2);
    app.snapshot.events[0].end = day_start + Duration::hours(1);
    let all_day = &mut app.snapshot.events[1];
    all_day.all_day = true;
    all_day.all_day_start_date = Some(FIXED_DAY);
    all_day.all_day_end_date_exclusive = FIXED_DAY.succ_opt();
    all_day.start = day_start;
    all_day.end = day_start + Duration::days(1);
    let early_id = app.snapshot.events[0].id.clone();
    let visible = app.visible_events();
    let first_timed = visible.iter().position(|event| !event.all_day).unwrap();
    assert!(visible[..first_timed].iter().all(|event| event.all_day));
    assert!(visible[first_timed..].iter().all(|event| !event.all_day));
    assert!(
        visible[first_timed..]
            .iter()
            .any(|event| event.id == early_id)
    );
}

/// Gives the new start and end of a timed event update.
fn updated_times(command: Option<AppCommand>) -> (DateTime<Utc>, DateTime<Utc>) {
    let Some(EventMutation::Update { event, .. }) = event_mutation(command) else {
        panic!("the key must update the event");
    };
    let EventTimeInput::Timed { start, end } = event.time else {
        panic!("the update must keep a timed event timed");
    };
    (start, end)
}

#[tokio::test]
async fn move_and_resize_keys_change_the_selected_event_time() {
    // Architecture review is 13:00 to 14:00 in Berlin (11:00 to 12:00 UTC).
    let utc = |day, hour, minute| Utc.with_ymd_and_hms(2026, 9, day, hour, minute, 0).unwrap();
    let alt = |character| KeyEvent::new(KeyCode::Char(character), KeyModifiers::ALT);
    let cases = [
        (alt('h'), (utc(9, 11, 0), utc(9, 12, 0))),
        (alt('l'), (utc(11, 11, 0), utc(11, 12, 0))),
        (alt('j'), (utc(10, 11, 15), utc(10, 12, 15))),
        (alt('k'), (utc(10, 10, 45), utc(10, 11, 45))),
        (key('J'), (utc(10, 11, 0), utc(10, 12, 15))),
        (key('K'), (utc(10, 11, 0), utc(10, 11, 45))),
    ];
    for (pressed, times) in cases {
        let mut app = app_on_fixed_day().await;
        assert!(app.select_visible_event_id("mock-review"));
        assert_eq!(app.config.event.move_step_minutes, 15);
        assert_eq!(updated_times(app.handle_key(pressed)), times, "{pressed:?}");
    }
}

#[tokio::test]
async fn refresh_retry_undo_and_redo_keys_dispatch_their_actions() {
    let mut app = app_on_fixed_day().await;
    assert!(matches!(
        app.handle_key(key('r')),
        Some(AppCommand::Worker(WorkerCommand::Refresh))
    ));
    assert!(matches!(
        app.handle_key(key('R')),
        Some(AppCommand::Worker(WorkerCommand::RefreshRange(_)))
    ));
    // The palette runs both actions too, so each action closes the overlays.
    for action in [UserAction::Refresh, UserAction::RetryVisibleRange] {
        app.handle_key(key(':'));
        assert!(app.execute_action(action.clone()).is_some(), "{action:?}");
        assert_eq!(app.mode(), Mode::Normal, "{action:?}");
    }

    assert!(app.handle_key(key('u')).is_none());
    assert_eq!(status_text(&app), Some("Nothing to undo"));
    let ctrl_r = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert!(app.handle_key(ctrl_r).is_none());
    assert_eq!(status_text(&app), Some("Nothing to redo"));
}

#[tokio::test]
async fn toggle_sidebar_action_shows_and_hides_sidebar() {
    let mut app = app_on_fixed_day().await;
    app.execute_action(UserAction::ToggleSidebar);
    assert!(app.sidebar_visible);
    assert_eq!(app.mode(), Mode::Calendars);

    app.execute_action(UserAction::ToggleSidebar);
    assert!(!app.sidebar_visible);
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn an_alt_key_in_the_years_moves_no_year() {
    let mut app = app_on_fixed_day().await;
    app.zoom = Zoom::Years;
    for code in [KeyCode::Char('h'), KeyCode::Char('j'), KeyCode::Left] {
        app.handle_key(KeyEvent::new(code, KeyModifiers::ALT));
        assert_eq!(app.active_date, FIXED_DAY, "{code:?}");
        assert_eq!(app.zoom, Zoom::Years, "{code:?}");
    }
}
