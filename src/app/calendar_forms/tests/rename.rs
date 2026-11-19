use super::*;

#[tokio::test]
async fn calendar_rename_form_is_capability_and_permission_gated() {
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
    app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
    assert!(app.calendar_text_form_mut().is_none());

    app.calendar_capabilities.can_update = true;
    app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarRename);
    assert_eq!(app.calendar_text_form_mut().unwrap().value.text(), "Work");
    app.calendar_text_form_mut().unwrap().value = "   ".into();
    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .is_none()
    );
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Calendar title is required")
    );

    app.calendar_text_form_mut().unwrap().value = "Work Renamed".into();
    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)),
        Some(AppCommand::Worker(WorkerCommand::RenameCalendar(RenameCalendarRequest { calendar_id, title })))
            if calendar_id == "work" && title == "Work Renamed"
    ));
    app.apply_update(WorkerUpdate::CalendarRenameFailed(
        CalendarError::CannotModifyMetadata,
    ));
    assert_eq!(app.mode(), Mode::CalendarRename);
    assert_eq!(
        app.calendar_text_form_mut().unwrap().value.text(),
        "Work Renamed"
    );

    app.reset_modals_to(Modal::CalendarManager);
    app.selected_calendar = app
        .snapshot
        .calendars
        .iter()
        .position(|calendar| calendar.id == "shared")
        .unwrap();
    app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
    assert!(app.calendar_text_form_mut().is_none());
    assert_eq!(app.mode(), Mode::CalendarManager);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("This calendar's metadata cannot be modified")
    );
}

#[test]
fn calendar_rename_selects_same_id_after_metadata_refresh() {
    let original = CalendarInfo {
        id: "work".into(),
        source_id: "mock-work".into(),
        permissions: CalendarPermissions {
            can_modify_metadata: true,
            ..CalendarPermissions::default()
        },
        title: "Work".into(),
        account: "Mock".into(),
        provider: "Mock".into(),
        color: "#336699".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    };
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars: vec![original.clone()],
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Utc::now()),
        },
    );
    app.enter_modal(Modal::CalendarEdit(CalendarTextForm::new(
        &original,
        CalendarAttribute::Title,
    )));
    app.mutation_state = MutationState::Saving;
    let mut renamed = original;
    renamed.title = "Work Renamed".into();
    app.apply_update(WorkerUpdate::CalendarRenameSucceeded(renamed.clone()));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: vec![renamed],
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert_eq!(app.mode(), Mode::CalendarManager);
    assert_eq!(app.snapshot.calendars[app.selected_calendar].id, "work");
    assert_eq!(
        app.snapshot.calendars[app.selected_calendar].title,
        "Work Renamed"
    );
}

#[tokio::test]
async fn calendar_rename_form_edits_the_title_and_esc_closes_the_color_form() {
    let mut app = app_in_calendar_manager().await;
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(modes(&app), [Mode::CalendarManager, Mode::CalendarRename]);
    for _ in 0.."Work".len() {
        press(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, "Job");
    press(&mut app, KeyCode::F(1));
    assert_eq!(app.calendar_text_form_mut().unwrap().value.text(), "Job");

    let command = save(&mut app);
    assert_eq!(
        command_text(command.as_ref()),
        worker_command_text(WorkerCommand::RenameCalendar(RenameCalendarRequest {
            calendar_id: "work".into(),
            title: "Job".into(),
        }))
    );
    app.apply_update(WorkerUpdate::CalendarSaving);
    app.apply_update(WorkerUpdate::CalendarRenameSucceeded(
        app.snapshot.calendars[0].clone(),
    ));
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert_eq!(
        status(&app),
        Some(("Calendar renamed", crate::app::StatusKind::Notice))
    );

    press(&mut app, KeyCode::Char('C'));
    assert_eq!(modes(&app), [Mode::CalendarManager, Mode::CalendarColor]);
    assert_eq!(
        app.calendar_text_form_mut().unwrap().value.text(),
        "#4C8DFF"
    );
    let command = save(&mut app);
    assert_eq!(
        command_text(command.as_ref()),
        worker_command_text(WorkerCommand::SetCalendarColor(SetCalendarColorRequest {
            calendar_id: "work".into(),
            color: "#4C8DFF".into(),
        }))
    );
    press(&mut app, KeyCode::Esc);
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert_eq!(app.mutation_state, MutationState::Idle);
}
