use super::*;

#[tokio::test]
async fn calendar_manager_preserves_calendar_selection_by_stable_id() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars: calendars.clone(),
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Timestamp::now()),
        },
    );
    app.selected_calendar = calendars
        .iter()
        .position(|calendar| calendar.id == "shared")
        .unwrap();
    app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);

    let mut refreshed = calendars;
    refreshed.reverse();
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: refreshed,
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Timestamp::now()),
    }));
    assert_eq!(app.snapshot.calendars[app.selected_calendar].id, "shared");

    app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarDetails);
    assert_eq!(app.calendar_details().unwrap().calendar_id, "shared");
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn calendar_manager_clears_removed_calendar_selection_safely() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars: calendars.clone(),
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Timestamp::now()),
        },
    );
    app.selected_calendar = calendars
        .iter()
        .position(|calendar| calendar.id == "calendar-delete-test")
        .unwrap();
    app.reset_modals_to(Modal::CalendarManager(CalendarManagerFocus::List));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: calendars
            .into_iter()
            .filter(|calendar| calendar.id != "calendar-delete-test")
            .collect(),
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Timestamp::now()),
    }));
    assert!(app.selected_calendar < app.snapshot.calendars.len());
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Selected calendar was removed")
    );
}

#[test]
fn calendar_manager_receives_backend_capabilities_without_actions() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.apply_update(WorkerUpdate::CalendarCapabilities(CalendarCapabilities {
        can_list_sources: true,
        can_create: true,
        can_update: true,
        can_change_color: true,
        can_delete: true,
    }));
    assert!(app.calendar_capabilities.can_create);
    assert!(app.calendar_capabilities.can_update);
    assert!(app.calendar_capabilities.can_change_color);
    assert!(app.calendar_capabilities.can_delete);
    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(app.mode(), Mode::CalendarManager);
}

#[tokio::test]
async fn calendar_delete_prevents_read_only_calendars_and_keeps_manager_usable_after_failure() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars,
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Timestamp::now()),
        },
    );
    app.reset_modals_to(Modal::CalendarManager(CalendarManagerFocus::List));
    app.calendar_capabilities.can_delete = true;
    app.selected_calendar = app
        .snapshot
        .calendars
        .iter()
        .position(|calendar| calendar.id == "shared")
        .unwrap();
    app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("This calendar cannot be deleted")
    );

    app.enter_modal(Modal::CalendarDeleteConfirm(CalendarDeleteConfirmation {
        calendar_id: "missing-calendar".into(),
        title: "Missing".into(),
    }));
    app.mutation_state = MutationState::Deleting;
    app.apply_update(WorkerUpdate::CalendarDeleteFailed(CalendarError::NotFound));
    assert_eq!(app.mode(), Mode::CalendarManager);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Calendar no longer exists")
    );
}

#[tokio::test]
async fn a_late_calendar_reply_keeps_an_event_editor_open() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars: calendars.clone(),
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Timestamp::now()),
        },
    );
    app.reset_modals_to(Modal::CalendarManager(CalendarManagerFocus::List));
    app.enter_modal(Modal::CalendarCreate(CalendarForm::new()));
    app.close_all_modals();
    app.begin_new_form();
    app.event_form_mut().unwrap().title = "New draft".into();

    app.apply_update(WorkerUpdate::CalendarCreateSucceeded(calendars[0].clone()));
    assert_eq!(app.mode(), Mode::Form);
    assert_eq!(app.event_form().unwrap().title.text(), "New draft");
}

#[tokio::test]
async fn a_late_calendar_reply_keeps_a_reopened_form_of_the_same_kind() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars: calendars.clone(),
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Timestamp::now()),
        },
    );
    app.calendar_sources = vec![CalendarSource {
        id: "source-test-1".into(),
        title: "Test Source".into(),
        source_type: "local".into(),
        is_writable: true,
    }];
    app.reset_modals_to(Modal::CalendarManager(CalendarManagerFocus::List));
    app.open_calendar_create();
    app.mutation_state = MutationState::Saving;
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    app.open_calendar_create();
    app.calendar_form_mut().unwrap().title = "Second draft".into();

    app.apply_update(WorkerUpdate::CalendarCreateSucceeded(calendars[0].clone()));
    assert_eq!(app.mode(), Mode::CalendarCreate);
    assert_eq!(
        app.calendar_form_mut().unwrap().title.text(),
        "Second draft"
    );
}

#[tokio::test]
async fn a_late_calendar_delete_failure_keeps_an_event_editor_open() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars,
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Timestamp::now()),
        },
    );
    app.begin_new_form();

    app.apply_update(WorkerUpdate::CalendarDeleteFailed(CalendarError::NotFound));
    assert_eq!(app.mode(), Mode::Form);
    assert_eq!(app.mutation_state, MutationState::Idle);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Calendar no longer exists")
    );
}

#[tokio::test]
async fn calendar_list_keys_move_the_selection_and_toggle_a_calendar() {
    let mut app = app_in_calendar_manager().await;

    press(&mut app, KeyCode::Char('k'));
    assert_eq!(app.selected_calendar, 0);
    press(&mut app, KeyCode::Char('j'));
    press(&mut app, KeyCode::Down);
    assert_eq!(app.selected_calendar, 2);
    press(&mut app, KeyCode::Up);
    assert_eq!(app.selected_calendar, 1);

    let hide = press(&mut app, KeyCode::Char(' '));
    assert_eq!(
        command_text(hide.as_ref()),
        worker_command_text(WorkerCommand::SetCalendarEnabled("personal".into(), false))
    );
    assert!(!app.snapshot.calendars[1].enabled);
    let show = press(&mut app, KeyCode::Enter);
    assert_eq!(
        command_text(show.as_ref()),
        worker_command_text(WorkerCommand::SetCalendarEnabled("personal".into(), true))
    );
    assert!(app.snapshot.calendars[1].enabled);

    assert!(press(&mut app, KeyCode::Char('z')).is_none());
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert_eq!(app.selected_calendar, 1);
}

#[tokio::test]
async fn q_and_esc_in_the_list_close_the_calendar_manager() {
    for code in [KeyCode::Char('q'), KeyCode::Esc] {
        let mut app = app_in_calendar_manager().await;
        assert!(press(&mut app, code).is_none());
        assert_eq!(modes(&app), [], "{code:?}");
        assert!(!app.should_quit, "{code:?}");
    }
}

#[tokio::test]
async fn tab_shift_tab_h_l_and_i_move_the_focus_between_the_panes() {
    let mut app = app_in_calendar_manager().await;
    press(&mut app, KeyCode::Char('j'));
    for (code, mode) in [
        (KeyCode::Tab, Mode::CalendarDetails),
        (KeyCode::Tab, Mode::CalendarManager),
        (KeyCode::BackTab, Mode::CalendarDetails),
        (KeyCode::BackTab, Mode::CalendarManager),
        (KeyCode::Char('l'), Mode::CalendarDetails),
    ] {
        press(&mut app, code);
        assert_eq!(modes(&app), [mode], "{code:?}");
    }
    assert_eq!(app.calendar_details().unwrap().calendar_id, "personal");
    // In the Name row, `h` and `l` are text.
    press(&mut app, KeyCode::Char('h'));
    press(&mut app, KeyCode::Char('l'));
    assert_eq!(modes(&app), [Mode::CalendarDetails]);
    assert_eq!(app.calendar_details().unwrap().name.text(), "Personalhl");
    // In the Color row, `h` returns to the list. The changed name asks first.
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('h'));
    assert_eq!(modes(&app), [Mode::CalendarDetails, Mode::DiscardConfirm]);
    press(&mut app, KeyCode::Char('n'));
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert_eq!(app.snapshot.calendars[1].title, "Personal");
    // The arrow keys never move the focus.
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Left);
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    // `e` only edits and never enters a box. `i` enters the details pane.
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    press(&mut app, KeyCode::Char('i'));
    assert_eq!(modes(&app), [Mode::CalendarDetails]);
}

#[tokio::test]
async fn calendar_manager_selection_stops_at_the_first_and_the_last_calendar() {
    let mut app = app_in_calendar_manager().await;
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(app.selected_calendar, 0);
    for _ in 0..8 {
        press(&mut app, KeyCode::Char('j'));
    }
    assert_eq!(app.selected_calendar, 4);
    press(&mut app, KeyCode::Up);
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(app.selected_calendar, 2);
    assert_eq!(modes(&app), [Mode::CalendarManager]);
}

#[tokio::test]
async fn calendar_manager_without_calendars_opens_no_details_and_no_delete() {
    let backend = crate::backend::MockBackend::seeded();
    let mut app = App::new(Config::default(), Snapshot::default());
    app.apply_update(WorkerUpdate::CalendarCapabilities(
        backend.calendar_capabilities().await.unwrap(),
    ));
    press(&mut app, KeyCode::Char('m'));

    for code in [
        KeyCode::Tab,
        KeyCode::Char('l'),
        KeyCode::Char('i'),
        KeyCode::Char('x'),
    ] {
        assert!(press(&mut app, code).is_none());
        assert_eq!(modes(&app), [Mode::CalendarManager], "{code:?}");
    }
    assert_eq!(status(&app), None);
}

#[tokio::test]
async fn a_question_mark_opens_the_help_and_the_help_returns_to_the_calendar_manager() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.handle_key(KeyEvent::new(KeyCode::Char('m'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);
    app.handle_key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Help);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);
}

#[tokio::test]
async fn the_calendar_list_without_calendars_sends_no_toggle() {
    let mut app = App::new(Config::default(), Snapshot::default());
    press(&mut app, KeyCode::Char('m'));
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert!(press(&mut app, KeyCode::Char(' ')).is_none());
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert_eq!(status(&app), None);
}

#[tokio::test]
async fn the_calendar_form_handlers_ignore_keys_without_their_form() {
    let mut app = app_with_calendar_data().await;
    let save = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert!(app.handle_calendar_create(save).is_none());
    assert!(app.handle_calendar_details(save).is_none());
    assert!(
        app.handle_calendar_delete_confirm(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(modes(&app), []);
    assert_eq!(app.mutation_state, MutationState::Idle);
    assert_eq!(status(&app), None);
}
