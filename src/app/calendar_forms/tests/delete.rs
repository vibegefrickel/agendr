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

    app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Calendar deletion is not supported")
    );

    app.calendar_capabilities.can_delete = true;
    app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarDeleteConfirm);
    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(app.mode(), Mode::CalendarDeleteConfirm);
    app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);

    app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);

    app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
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
}
