use super::*;

#[test]
fn calendar_create_form_is_capability_gated_and_preserves_failures() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.reset_modals_to(Modal::CalendarManager(CalendarManagerFocus::List));
    app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
    assert!(app.calendar_form_mut().is_none());

    app.calendar_capabilities.can_create = true;
    app.calendar_sources = vec![CalendarSource {
        id: "source-test-1".into(),
        title: "Test Source".into(),
        source_type: "local".into(),
        is_writable: true,
    }];
    app.handle_key(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarCreate);
    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .is_none()
    );
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Calendar title is required")
    );

    let form = app.calendar_form_mut().unwrap();
    form.title = "New Calendar".into();
    form.source_index = Some(0);
    let command = app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    assert!(matches!(
        command,
        Some(AppCommand::Worker(WorkerCommand::CreateCalendar(CreateCalendarRequest { source_id, .. })))
            if source_id == "source-test-1"
    ));
    app.apply_update(WorkerUpdate::CalendarCreateFailed(
        CalendarError::PermissionDenied,
    ));
    assert_eq!(app.mode(), Mode::CalendarCreate);
    assert_eq!(
        app.calendar_form_mut().unwrap().title.text(),
        "New Calendar"
    );
    assert_eq!(app.mutation_state, MutationState::Failed);
}

#[test]
fn calendar_create_selects_the_created_calendar_after_metadata_refresh() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.enter_modal(Modal::CalendarCreate(CalendarForm::new()));
    app.mutation_state = MutationState::Saving;
    let created = CalendarInfo {
        id: "calendar-created".into(),
        source_id: "source-test-1".into(),
        permissions: CalendarPermissions::default(),
        title: "Created".into(),
        account: "Test".into(),
        provider: "Local".into(),
        color: "#336699".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    };
    app.apply_update(WorkerUpdate::CalendarCreateSucceeded(created.clone()));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: vec![created],
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Timestamp::now()),
    }));
    assert_eq!(app.mode(), Mode::CalendarManager);
    assert_eq!(
        app.snapshot.calendars[app.selected_calendar].id,
        "calendar-created"
    );
}

#[tokio::test]
async fn calendar_create_form_edits_its_rows_and_sends_one_request() {
    let mut app = app_in_calendar_manager().await;
    press(&mut app, KeyCode::Char('a'));
    assert_eq!(modes(&app), [Mode::CalendarManager, Mode::CalendarCreate]);

    type_text(&mut app, "Teams");
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Tab);
    for _ in 0.."5E9EFF".len() {
        press(&mut app, KeyCode::Backspace);
    }
    type_text(&mut app, "12ab3");
    assert!(save(&mut app).is_none());
    assert_eq!(
        status(&app),
        Some((
            "Calendar color must use #RRGGBB",
            crate::app::StatusKind::Error
        ))
    );
    type_text(&mut app, "4");

    press(&mut app, KeyCode::Up);
    assert_eq!(
        app.calendar_form_mut().unwrap().field(),
        CalendarFormField::Title
    );
    press(&mut app, KeyCode::BackTab);
    assert_eq!(
        app.calendar_form_mut().unwrap().field(),
        CalendarFormField::Source
    );
    type_text(&mut app, "x");
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::F(1));
    let sources = app.calendar_sources.clone();
    let form = app.calendar_form_mut().unwrap();
    assert_eq!(
        (form.title.text(), form.color.text(), form.source_index),
        ("Team", "#12ab34", None)
    );
    assert_eq!(form.value(&sources), "Select a source");
    assert!(save(&mut app).is_none());
    assert_eq!(
        status(&app),
        Some(("Select a calendar source", crate::app::StatusKind::Error))
    );

    let mut chosen = Vec::new();
    for code in [
        KeyCode::Right,
        KeyCode::Char(' '),
        KeyCode::Left,
        KeyCode::Left,
        KeyCode::Right,
    ] {
        press(&mut app, code);
        let sources = app.calendar_sources.clone();
        chosen.push(app.calendar_form_mut().unwrap().value(&sources));
    }
    assert_eq!(
        chosen,
        [
            "Google Workspace (caldav)",
            "iCloud (icloud)",
            "Google Workspace (caldav)",
            "Restricted Account (other)",
            "Google Workspace (caldav)",
        ]
    );

    // The arrow keys change only the source row.
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Tab);
    press(&mut app, KeyCode::Left);
    assert_eq!(app.calendar_form_mut().unwrap().source_index, Some(0));

    let command = save(&mut app);
    assert_eq!(
        command_text(command.as_ref()),
        worker_command_text(WorkerCommand::CreateCalendar(CreateCalendarRequest {
            title: "Team".into(),
            color: "#12ab34".into(),
            source_id: "mock-work".into(),
        }))
    );
    assert_eq!(app.mutation_state, MutationState::Saving);
    assert!(save(&mut app).is_none());
    assert_eq!(modes(&app), [Mode::CalendarManager, Mode::CalendarCreate]);
}

#[tokio::test]
async fn first_left_on_the_source_row_selects_the_last_source() {
    let mut app = app_in_calendar_manager().await;
    press(&mut app, KeyCode::Char('a'));
    press(&mut app, KeyCode::BackTab);

    press(&mut app, KeyCode::Left);

    let sources = app.calendar_sources.clone();
    assert_eq!(
        app.calendar_form_mut().unwrap().value(&sources),
        "Restricted Account (other)"
    );
}

#[test]
fn default_calendar_form_is_the_empty_form() {
    let form = CalendarForm::default();
    assert_eq!(
        (
            form.title.text(),
            form.color.text(),
            form.source_index,
            form.field()
        ),
        ("", "#5E9EFF", None, CalendarFormField::Title)
    );
}

#[tokio::test]
async fn calendar_create_without_sources_asks_for_a_refresh() {
    let mut app = app_in_calendar_manager().await;
    app.apply_update(WorkerUpdate::CalendarSources(vec![]));

    press(&mut app, KeyCode::Char('a'));

    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert_eq!(
        status(&app),
        Some((
            "Calendar sources are unavailable; refresh and try again",
            crate::app::StatusKind::Error
        ))
    );
}
