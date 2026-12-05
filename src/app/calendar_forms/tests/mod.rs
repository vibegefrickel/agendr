use super::*;
use crate::{
    app::{App, AppCommand, Modal, Mode, history::MutationState, worker::WorkerUpdate},
    backend::CalendarBackend,
    config::Config,
    model::{
        AuthorizationStatus, CalendarError, CalendarInfo, CalendarPermissions,
        DeleteCalendarRequest, DeleteCalendarResponse, Snapshot,
    },
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::Timestamp;

mod create;
mod delete;
mod details;
mod failures;
mod manager;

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
            updated_at: Some(Timestamp::now()),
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

/// Gives the app of `app_with_calendar_data` with the Calendar Manager open through `m`.
async fn app_in_calendar_manager() -> App {
    let mut app = app_with_calendar_data().await;
    press(&mut app, KeyCode::Char('m'));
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

/// Opens the form of `change` in the Calendar Manager and sends it, as the user does.
fn submit_calendar_change(app: &mut App, change: CalendarChange) -> Option<AppCommand> {
    match change {
        CalendarChange::Create => {
            press(app, KeyCode::Char('a'));
            type_text(app, "Team");
            press(app, KeyCode::BackTab);
            press(app, KeyCode::Right);
            save(app)
        }
        CalendarChange::Rename => {
            press(app, KeyCode::Tab);
            type_text(app, " 2");
            save(app)
        }
        CalendarChange::Color => {
            press(app, KeyCode::Tab);
            press(app, KeyCode::Down);
            press(app, KeyCode::Right);
            save(app)
        }
        CalendarChange::Delete => {
            press(app, KeyCode::Char('x'));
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
