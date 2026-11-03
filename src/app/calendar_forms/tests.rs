use super::*;
use crate::{
    app::{App, AppCommand, Modal, history::MutationState, worker::WorkerUpdate},
    backend::CalendarBackend,
    config::Config,
    model::{
        AuthorizationStatus, CalendarError, CalendarPermissions, DeleteCalendarRequest,
        DeleteCalendarResponse, Snapshot,
    },
};
use chrono::Utc;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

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
            updated_at: Some(Utc::now()),
        },
    );
    app.selected_calendar = calendars
        .iter()
        .position(|calendar| calendar.id == "shared")
        .unwrap();
    app.handle_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManager);

    let mut refreshed = calendars;
    refreshed.reverse();
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: refreshed,
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert_eq!(app.snapshot.calendars[app.selected_calendar].id, "shared");

    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::CalendarManagerDetails);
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
            updated_at: Some(Utc::now()),
        },
    );
    app.selected_calendar = calendars
        .iter()
        .position(|calendar| calendar.id == "calendar-delete-test")
        .unwrap();
    app.reset_modals_to(Modal::CalendarManager);
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: calendars
            .into_iter()
            .filter(|calendar| calendar.id != "calendar-delete-test")
            .collect(),
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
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
        app.handle_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE))
            .is_none()
    );
    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(app.mode(), Mode::CalendarManager);
}

#[test]
fn calendar_create_form_is_capability_gated_and_preserves_failures() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.reset_modals_to(Modal::CalendarManager);
    app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
    assert!(app.calendar_form_mut().is_none());

    app.calendar_capabilities.can_create = true;
    app.calendar_sources = vec![CalendarSource {
        id: "source-test-1".into(),
        title: "Test Source".into(),
        source_type: "local".into(),
        is_writable: true,
    }];
    app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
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
    assert_eq!(app.calendar_form_mut().unwrap().title, "New Calendar");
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
    };
    app.apply_update(WorkerUpdate::CalendarCreateSucceeded(created.clone()));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: vec![created],
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert_eq!(app.mode(), Mode::CalendarManager);
    assert_eq!(
        app.snapshot.calendars[app.selected_calendar].id,
        "calendar-created"
    );
}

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
    assert_eq!(app.calendar_text_form_mut().unwrap().value, "Work");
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
    assert_eq!(app.calendar_text_form_mut().unwrap().value, "Work Renamed");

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
    assert_eq!(app.calendar_text_form_mut().unwrap().value, "#4C8DFF");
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
    assert_eq!(app.calendar_text_form_mut().unwrap().value, "#336699");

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
            updated_at: Some(Utc::now()),
        },
    );
    app.reset_modals_to(Modal::CalendarManager);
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
            updated_at: Some(Utc::now()),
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
        updated_at: Some(Utc::now()),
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
            updated_at: Some(Utc::now()),
        },
    );
    app.reset_modals_to(Modal::CalendarManager);
    app.calendar_capabilities.can_delete = true;
    app.selected_calendar = app
        .snapshot
        .calendars
        .iter()
        .position(|calendar| calendar.id == "shared")
        .unwrap();
    app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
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
            updated_at: Some(Utc::now()),
        },
    );
    app.reset_modals_to(Modal::CalendarManager);
    app.enter_modal(Modal::CalendarCreate(CalendarForm::new()));
    app.close_all_modals();
    app.begin_new_form();
    app.event_form_mut().unwrap().title = "New draft".into();

    app.apply_update(WorkerUpdate::CalendarCreateSucceeded(calendars[0].clone()));
    assert_eq!(app.mode(), Mode::Form);
    assert_eq!(app.event_form().unwrap().title, "New draft");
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
            updated_at: Some(Utc::now()),
        },
    );
    app.calendar_sources = vec![CalendarSource {
        id: "source-test-1".into(),
        title: "Test Source".into(),
        source_type: "local".into(),
        is_writable: true,
    }];
    app.reset_modals_to(Modal::CalendarManager);
    app.open_calendar_create();
    app.mutation_state = MutationState::Saving;
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    app.open_calendar_create();
    app.calendar_form_mut().unwrap().title = "Second draft".into();

    app.apply_update(WorkerUpdate::CalendarCreateSucceeded(calendars[0].clone()));
    assert_eq!(app.mode(), Mode::CalendarCreate);
    assert_eq!(app.calendar_form_mut().unwrap().title, "Second draft");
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
            updated_at: Some(Utc::now()),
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
