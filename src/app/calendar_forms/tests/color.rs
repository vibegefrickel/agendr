use super::*;

#[tokio::test]
async fn calendar_color_form_validates_and_preserves_typed_failures() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars,
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Utc::now()),
        },
    );
    app.reset_modals_to(Modal::CalendarManager);
    app.handle_key(KeyEvent::new(KeyCode::Char('C'), KeyModifiers::NONE));
    assert!(app.calendar_text_form_mut().is_none());

    app.calendar_capabilities.can_change_color = true;
    app.handle_key(KeyEvent::new(KeyCode::Char('C'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarColor);
    assert_eq!(
        app.calendar_text_form_mut().unwrap().value.text(),
        "#4C8DFF"
    );
    app.calendar_text_form_mut().unwrap().value = "red".into();
    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .is_none()
    );
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Calendar color must use #RRGGBB")
    );

    app.calendar_text_form_mut().unwrap().value = "#336699".into();
    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)),
        Some(AppCommand::Worker(WorkerCommand::SetCalendarColor(SetCalendarColorRequest { calendar_id, color })))
            if calendar_id == "work" && color == "#336699"
    ));
    app.apply_update(WorkerUpdate::CalendarColorFailed(
        CalendarError::PermissionDenied,
    ));
    assert_eq!(app.mode(), Mode::CalendarColor);
    assert_eq!(
        app.calendar_text_form_mut().unwrap().value.text(),
        "#336699"
    );

    app.reset_modals_to(Modal::CalendarManager);
    app.selected_calendar = app
        .snapshot
        .calendars
        .iter()
        .position(|calendar| calendar.id == "shared")
        .unwrap();
    app.handle_key(KeyEvent::new(KeyCode::Char('C'), KeyModifiers::NONE));
    assert!(app.calendar_text_form_mut().is_none());
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Calendar metadata is read-only")
    );
}

#[test]
fn calendar_color_form_rejects_signed_hex_digits() {
    for color in ["#+f+f+f", "#-10000", "#+FF00F"] {
        let form = CalendarTextForm {
            calendar_id: "work".into(),
            attribute: CalendarAttribute::Color,
            value: color.into(),
        };
        assert_eq!(
            form.to_command().unwrap_err(),
            "Calendar color must use #RRGGBB",
            "{color:?}"
        );
        assert!(!is_hex_color(color), "{color:?}");
    }
    assert!(is_hex_color("#336699"));
}

#[test]
fn calendar_color_keeps_selection_after_metadata_refresh() {
    let calendar = CalendarInfo {
        id: "work".into(),
        source_id: "mock-work".into(),
        permissions: CalendarPermissions {
            can_modify_metadata: true,
            ..CalendarPermissions::default()
        },
        title: "Work".into(),
        account: "Mock".into(),
        provider: "Mock".into(),
        color: "#4C8DFF".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    };
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars: vec![calendar.clone()],
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Utc::now()),
        },
    );
    app.reset_modals_to(Modal::CalendarManager);
    app.enter_modal(Modal::CalendarEdit(CalendarTextForm::new(
        &calendar,
        CalendarAttribute::Color,
    )));
    app.mutation_state = MutationState::Saving;
    let mut updated = calendar;
    updated.color = "#FF5500".into();
    app.apply_update(WorkerUpdate::CalendarColorSucceeded(updated.clone()));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: vec![updated],
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert_eq!(app.mode(), Mode::CalendarManager);
    assert_eq!(app.snapshot.calendars[app.selected_calendar].id, "work");
    assert_eq!(
        app.snapshot.calendars[app.selected_calendar].color,
        "#FF5500"
    );
}
