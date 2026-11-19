//! The user actions and their dispatcher: the one path from a key, the palette or a drop to
//! an event workflow.

use crate::{
    app::{App, AppCommand, Modal, QueryList, Zoom, drag::EventMoveTarget, worker::WorkerCommand},
    model::Event,
};
use chrono::NaiveDate;
use tuilibr::text_field::TextField;

/// An intent of the keys, the palette or the pointer. `App::execute_action` is the only entry
/// that starts an event workflow from the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserAction {
    /// Opens the event editor with an empty form.
    CreateEvent,
    /// Opens the insert line for the active date.
    InsertEvent,
    /// Opens the editor for the event with this id.
    EditEvent(String),
    /// Opens the editor with a copy of the event with this id.
    DuplicateEvent(String),
    /// Asks to delete the event with this id.
    DeleteEvent(String),
    /// Moves an event to a new place.
    MoveEvent {
        /// The id of the event that moves.
        event_id: String,
        /// The new day and time of the event.
        target: EventMoveTarget,
    },
    /// Opens the search list.
    Search,
    /// Opens the date jump input.
    OpenDateJump,
    /// Selects this date and loads its range.
    GoToDate(NaiveDate),
    /// Selects today.
    Today,
    /// Zooms in one level.
    ZoomIn,
    /// Zooms out one level.
    ZoomOut,
    /// Loads the visible range again from the calendars.
    Refresh,
    /// Retries the load of the visible range after an error.
    RetryVisibleRange,
    /// Opens the Calendar Manager with the focus in the calendar list.
    OpenCalendarManager,
    /// Shows or hides the selected calendar of the Calendar Manager.
    ToggleSelectedCalendar,
    /// Undo and redo replay a confirmed record through the normal worker commands.
    Undo,
    /// Replays the last undone change again.
    Redo,
}

impl App {
    /// Runs an event action on the selected event.
    pub(super) fn selected_event_action(
        &mut self,
        action: impl FnOnce(String) -> UserAction,
    ) -> Option<AppCommand> {
        let Some(event) = self.selected_event_ref() else {
            self.set_error("Select an event first");
            return None;
        };
        self.execute_action(action(event.id.clone()))
    }

    /// Finds the visible event of an action. A missing event sets the error.
    pub(super) fn action_event(&mut self, id: &str) -> Option<Event> {
        let event = self
            .visible_events()
            .into_iter()
            .find(|event| event.id == id)
            .cloned();
        if event.is_none() {
            self.set_error("Event no longer exists");
        }
        event
    }

    /// Runs one action. If the action needs the worker, it gives the worker command.
    pub fn execute_action(&mut self, action: UserAction) -> Option<AppCommand> {
        self.execute_action_at(action, self.clock.today())
    }

    /// Runs one action with `today` as the current date, so that a test fixes the date.
    pub(super) fn execute_action_at(
        &mut self,
        action: UserAction,
        today: NaiveDate,
    ) -> Option<AppCommand> {
        match action {
            UserAction::CreateEvent => self.begin_new_form(),
            UserAction::InsertEvent => self.begin_insert_line(),
            UserAction::EditEvent(id) => {
                let event = self.action_event(&id)?;
                self.begin_edit_event(event);
            }
            UserAction::DuplicateEvent(id) => {
                let event = self.action_event(&id)?;
                self.begin_duplicate_event(&event);
            }
            UserAction::DeleteEvent(id) => {
                let event = self.action_event(&id)?;
                self.begin_delete_event(event);
            }
            UserAction::MoveEvent { event_id, target } => {
                let event = self.action_event(&event_id)?;
                return self.begin_move_event(event, target, None);
            }
            UserAction::Search => self.enter_modal(Modal::Search(QueryList::default())),
            UserAction::OpenDateJump => {
                // When the date jump closes, the palette below shows all commands again.
                if let Some(Modal::Palette(palette)) = self.modal_mut() {
                    palette.query = TextField::default();
                }
                self.enter_modal(Modal::DateJump(TextField::default()));
            }
            UserAction::GoToDate(date) => {
                self.select_date(date);
                self.keep_date_in_years_grid();
                self.close_all_modals();
                self.set_notice(format!("Loading {}…", self.active_date.format("%B %Y")));
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            UserAction::Today => {
                return Some(self.go_to_today_at(today).into());
            }
            UserAction::ZoomIn => return self.step_zoom(Zoom::zoom_in),
            UserAction::ZoomOut => return self.step_zoom(Zoom::zoom_out),
            UserAction::Refresh => {
                self.close_all_modals();
                return Some(WorkerCommand::Refresh.into());
            }
            UserAction::RetryVisibleRange => {
                self.close_all_modals();
                return Some(WorkerCommand::RefreshRange(self.visible_range_request()).into());
            }
            UserAction::OpenCalendarManager => self.open_calendar_manager(),
            UserAction::ToggleSelectedCalendar => return self.toggle_selected_calendar(),
            UserAction::Undo => return self.execute_history(true).map(AppCommand::from),
            UserAction::Redo => return self.execute_history(false).map(AppCommand::from),
        }
        None
    }
}
