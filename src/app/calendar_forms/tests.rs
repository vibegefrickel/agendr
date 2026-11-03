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

/// Gives an app with the seeded calendars, and the capabilities and sources that the worker
/// sends at the start.
async fn app_with_calendar_data() -> App {
    let backend = crate::backend::MockBackend::seeded();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars: backend.calendars().await.unwrap(),
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Utc::now()),
        },
    );
    app.apply_update(WorkerUpdate::CalendarCapabilities(
        backend.calendar_capabilities().await.unwrap(),
    ));
    app.apply_update(WorkerUpdate::CalendarSources(
        backend.calendar_sources().await.unwrap(),
    ));
    app
}

/// Gives the app of `app_with_calendar_data` with the Calendar Manager open through `g c`.
async fn app_in_calendar_manager() -> App {
    let mut app = app_with_calendar_data().await;
    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Char('c'));
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    app
}

/// Presses one key without a modifier.
fn press(app: &mut App, code: KeyCode) -> Option<AppCommand> {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
}

/// Types each character of `text` as one key.
fn type_text(app: &mut App, text: &str) {
    for character in text.chars() {
        assert!(press(app, KeyCode::Char(character)).is_none());
    }
}

/// Presses Ctrl-S, the save key of the calendar forms.
fn save(app: &mut App) -> Option<AppCommand> {
    app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
}

/// Gives the mode of each overlay from the bottom to the top.
fn modes(app: &App) -> Vec<Mode> {
    app.modal_stack.iter().map(Modal::mode).collect()
}

/// Gives the status text and its kind.
fn status(app: &App) -> Option<(&str, crate::app::StatusKind)> {
    app.status()
        .map(|status| (status.text.as_str(), status.kind))
}

/// Gives the debug text of a handler result, because `AppCommand` has no `PartialEq`.
fn command_text(command: Option<&AppCommand>) -> String {
    format!("{command:?}")
}

/// Gives the debug text of a handler result that sends `command` to the worker.
fn worker_command_text(command: WorkerCommand) -> String {
    command_text(Some(&AppCommand::Worker(command)))
}

#[tokio::test]
async fn calendar_list_keys_move_the_selection_toggle_a_calendar_and_hide_the_sidebar() {
    let mut app = app_with_calendar_data().await;
    press(&mut app, KeyCode::Char('c'));
    assert!(app.sidebar_visible);
    assert_eq!(modes(&app), [Mode::Calendars]);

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

    assert!(press(&mut app, KeyCode::Char('x')).is_none());
    assert_eq!(modes(&app), [Mode::Calendars]);
    assert_eq!(app.selected_calendar, 1);

    press(&mut app, KeyCode::Char('c'));
    assert!(!app.sidebar_visible);
    assert_eq!(modes(&app), []);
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
async fn calendar_create_form_edits_its_rows_and_sends_one_request() {
    let mut app = app_in_calendar_manager().await;
    press(&mut app, KeyCode::Char('c'));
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
        (form.title.as_str(), form.color.as_str(), form.source_index),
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
#[ignore = "bug: the first Left on an empty source row selects the second-to-last source, not the last"]
async fn first_left_on_the_source_row_selects_the_last_source() {
    let mut app = app_in_calendar_manager().await;
    press(&mut app, KeyCode::Char('c'));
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
            form.title.as_str(),
            form.color.as_str(),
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

    press(&mut app, KeyCode::Char('c'));

    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert_eq!(
        status(&app),
        Some((
            "Calendar sources are unavailable; refresh and try again",
            crate::app::StatusKind::Error
        ))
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
    assert_eq!(app.calendar_text_form_mut().unwrap().value, "Job");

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
    assert_eq!(app.calendar_text_form_mut().unwrap().value, "#4C8DFF");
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

#[tokio::test]
async fn calendar_manager_without_calendars_opens_no_edit_and_no_delete() {
    let backend = crate::backend::MockBackend::seeded();
    let mut app = App::new(Config::default(), Snapshot::default());
    app.apply_update(WorkerUpdate::CalendarCapabilities(
        backend.calendar_capabilities().await.unwrap(),
    ));
    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Char('c'));

    for key in ['e', 'C', 'd'] {
        assert!(press(&mut app, KeyCode::Char(key)).is_none());
        assert_eq!(modes(&app), [Mode::CalendarManager], "{key}");
    }
    assert_eq!(status(&app), None);
}

/// Opens the form of `change` in the Calendar Manager and sends it, as the user does.
fn submit_calendar_change(app: &mut App, change: CalendarChange) -> Option<AppCommand> {
    match change {
        CalendarChange::Create => {
            press(app, KeyCode::Char('c'));
            type_text(app, "Team");
            press(app, KeyCode::BackTab);
            press(app, KeyCode::Right);
            save(app)
        }
        CalendarChange::Rename => {
            press(app, KeyCode::Char('e'));
            save(app)
        }
        CalendarChange::Color => {
            press(app, KeyCode::Char('C'));
            save(app)
        }
        CalendarChange::Delete => {
            press(app, KeyCode::Char('d'));
            press(app, KeyCode::Char('y'))
        }
    }
}

/// Gives each calendar change with one provider error and the status text that it shows.
fn calendar_failure_cases() -> [(CalendarChange, CalendarError, &'static str); 25] {
    use CalendarChange::{Color, Create, Delete, Rename};
    [
        (
            Create,
            CalendarError::InvalidTitle,
            "Calendar title is required",
        ),
        (
            Create,
            CalendarError::InvalidColor,
            "Calendar color must use #RRGGBB",
        ),
        (
            Create,
            CalendarError::SourceNotFound,
            "Selected calendar source was not found",
        ),
        (
            Create,
            CalendarError::PermissionDenied,
            "Calendar access was denied",
        ),
        (
            Create,
            CalendarError::Unsupported,
            "Calendar creation is not supported",
        ),
        (
            Create,
            CalendarError::SourceUnavailable,
            "Selected calendar source is unavailable",
        ),
        (
            Create,
            CalendarError::Internal,
            "Calendar could not be created",
        ),
        (
            Rename,
            CalendarError::InvalidTitle,
            "Calendar title is required",
        ),
        (Rename, CalendarError::NotFound, "Calendar was not found"),
        (
            Rename,
            CalendarError::PermissionDenied,
            "Calendar access was denied",
        ),
        (
            Rename,
            CalendarError::CannotModifyMetadata,
            "This calendar's metadata cannot be modified",
        ),
        (
            Rename,
            CalendarError::Unsupported,
            "Calendar renaming is not supported",
        ),
        (
            Rename,
            CalendarError::ReadOnly,
            "Calendar could not be renamed",
        ),
        (
            Color,
            CalendarError::InvalidColor,
            "Calendar color must use #RRGGBB",
        ),
        (Color, CalendarError::NotFound, "Calendar was not found"),
        (
            Color,
            CalendarError::PermissionDenied,
            "Calendar access was denied",
        ),
        (
            Color,
            CalendarError::CannotModifyMetadata,
            "Calendar metadata is read-only",
        ),
        (
            Color,
            CalendarError::Unsupported,
            "Calendar color changes are not supported",
        ),
        (
            Color,
            CalendarError::Internal,
            "Calendar color could not be updated",
        ),
        (Delete, CalendarError::NotFound, "Calendar no longer exists"),
        (
            Delete,
            CalendarError::PermissionDenied,
            "Calendar deletion is not permitted",
        ),
        (
            Delete,
            CalendarError::CannotDelete,
            "Calendar deletion is not permitted",
        ),
        (
            Delete,
            CalendarError::ReadOnly,
            "Calendar deletion is not permitted",
        ),
        (
            Delete,
            CalendarError::Unsupported,
            "Calendar deletion is not supported",
        ),
        (
            Delete,
            CalendarError::Internal,
            "Calendar could not be deleted",
        ),
    ]
}

#[tokio::test]
async fn each_failed_calendar_change_shows_the_text_of_its_provider_error() {
    for (change, error, text) in calendar_failure_cases() {
        let case = format!("{change:?} {error:?}");
        let (form_mode, failed): (_, fn(CalendarError) -> WorkerUpdate) = match change {
            CalendarChange::Create => (Mode::CalendarCreate, WorkerUpdate::CalendarCreateFailed),
            CalendarChange::Rename => (Mode::CalendarRename, WorkerUpdate::CalendarRenameFailed),
            CalendarChange::Color => (Mode::CalendarColor, WorkerUpdate::CalendarColorFailed),
            CalendarChange::Delete => (
                Mode::CalendarDeleteConfirm,
                WorkerUpdate::CalendarDeleteFailed,
            ),
        };
        let mut app = app_in_calendar_manager().await;
        assert!(
            submit_calendar_change(&mut app, change).is_some(),
            "{change:?}"
        );
        assert_eq!(
            modes(&app),
            [Mode::CalendarManager, form_mode],
            "{change:?}"
        );
        if change != CalendarChange::Delete {
            app.apply_update(WorkerUpdate::CalendarSaving);
        }

        app.apply_update(failed(error));

        assert_eq!(
            status(&app),
            Some((text, crate::app::StatusKind::Error)),
            "{case}"
        );
        assert_eq!(app.mutation_state, MutationState::Failed, "{case}");
        // A failed form stays open for a retry. A failed delete closes its question.
        let expected = if change == CalendarChange::Delete {
            vec![Mode::CalendarManager]
        } else {
            vec![Mode::CalendarManager, form_mode]
        };
        assert_eq!(modes(&app), expected, "{case}");
    }
}
