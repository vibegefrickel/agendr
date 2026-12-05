use super::*;

#[tokio::test]
async fn calendar_delete_is_capability_permission_gated_and_requires_y_confirmation() {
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
    app.selected_calendar = app
        .snapshot
        .calendars
        .iter()
        .position(|calendar| calendar.id == "calendar-delete-test")
        .unwrap();

    app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Calendar deletion is not supported")
    );

    app.calendar_capabilities.can_delete = true;
    app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarDeleteConfirm);
    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(app.mode(), Mode::CalendarDeleteConfirm);
    app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);

    app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);

    // The alias `q` keeps the calendar. An unknown key leaves the question open.
    app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(app.mode(), Mode::CalendarDeleteConfirm);
    app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);

    app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    let command = app.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
    assert!(matches!(
        command,
        Some(AppCommand::Worker(WorkerCommand::DeleteCalendar(DeleteCalendarRequest { calendar_id })))
            if calendar_id == "calendar-delete-test"
    ));
    assert_eq!(app.mutation_state, MutationState::Deleting);
    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE))
            .is_none()
    );
}

#[tokio::test]
async fn calendar_delete_removes_metadata_and_uses_next_then_previous_selection() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let deleted_index = calendars
        .iter()
        .position(|calendar| calendar.id == "calendar-delete-test")
        .unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars: calendars.clone(),
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Timestamp::now()),
        },
    );
    app.selected_calendar = deleted_index;
    app.enter_modal(Modal::CalendarDeleteConfirm(CalendarDeleteConfirmation {
        calendar_id: "calendar-delete-test".into(),
        title: "Delete Me".into(),
    }));
    app.mutation_state = MutationState::Deleting;
    app.apply_update(WorkerUpdate::CalendarDeleteSucceeded(
        DeleteCalendarResponse {
            calendar_id: "calendar-delete-test".into(),
        },
    ));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: calendars
            .into_iter()
            .filter(|calendar| calendar.id != "calendar-delete-test")
            .collect(),
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Timestamp::now()),
    }));
    assert_eq!(app.mode(), Mode::CalendarManager);
    assert!(app.calendar_delete_confirmation().is_none());
    assert!(
        app.snapshot
            .calendars
            .iter()
            .all(|calendar| calendar.id != "calendar-delete-test")
    );
    let expected_index = deleted_index.min(app.snapshot.calendars.len() - 1);
    assert_eq!(app.selected_calendar, expected_index);
    assert_eq!(
        app.visible_message(),
        Some(crate::app::VisibleStatus::Notice("Calendar deleted"))
    );
}

#[tokio::test]
async fn the_delete_of_the_last_calendar_keeps_the_deleted_notice() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let only = calendars
        .into_iter()
        .filter(|calendar| calendar.id == "calendar-delete-test")
        .collect::<Vec<_>>();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars: only,
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Timestamp::now()),
        },
    );
    app.reset_modals_to(Modal::CalendarManager(CalendarManagerFocus::List));
    app.enter_modal(Modal::CalendarDeleteConfirm(CalendarDeleteConfirmation {
        calendar_id: "calendar-delete-test".into(),
        title: "Delete Me".into(),
    }));
    app.mutation_state = MutationState::Deleting;
    app.apply_update(WorkerUpdate::CalendarDeleteSucceeded(
        DeleteCalendarResponse {
            calendar_id: "calendar-delete-test".into(),
        },
    ));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: vec![],
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Timestamp::now()),
    }));
    assert_eq!(app.mode(), Mode::CalendarManager);
    assert_eq!(app.selected_calendar, 0);
    assert_eq!(
        app.visible_message(),
        Some(crate::app::VisibleStatus::Notice("Calendar deleted"))
    );
}

#[tokio::test]
async fn the_calendar_delete_question_names_the_calendar_and_then_the_progress() {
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
    app.calendar_capabilities.can_delete = true;
    app.reset_modals_to(Modal::CalendarManager(CalendarManagerFocus::List));
    app.selected_calendar = app
        .snapshot
        .calendars
        .iter()
        .position(|calendar| calendar.id == "calendar-delete-test")
        .unwrap();
    let title = app.snapshot.calendars[app.selected_calendar].title.clone();
    app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));

    let question = app.question().unwrap();
    let view = question.view();
    assert_eq!(
        view.text,
        format!("delete calendar “{title}” (can remove its events)")
    );
    assert_eq!(view.answers, &[('y', "delete")]);
    assert_eq!(view.cancel, "keep");

    app.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
    let question = app.question().unwrap();
    let view = question.view();
    assert_eq!(view.text, format!("deleting calendar “{title}”…"));
    assert!(view.answers.is_empty());
    assert!(view.cancel.is_empty());
}
