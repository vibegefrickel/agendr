//! The user actions and their dispatcher: the one path from a key, the palette or a drop to
//! an event workflow.

use crate::{
    app::{
        AgendaAnchor, App, AppCommand, Modal, QueryList, Zoom, drag::EventMoveTarget,
        worker::WorkerCommand,
    },
    model::Event,
};
use chrono::NaiveDate;

/// An intent of the keys, the palette or the pointer. `App::execute_action` is the only entry
/// that starts an event workflow from the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserAction {
    CreateEvent,
    QuickAdd,
    /// Opens the insert line for the active date.
    InsertEvent,
    EditEvent(String),
    DuplicateEvent(String),
    DeleteEvent(String),
    MoveEvent {
        event_id: String,
        target: EventMoveTarget,
    },
    Search,
    OpenDateJump,
    GoToDate(NaiveDate),
    Today,
    ZoomIn,
    ZoomOut,
    Refresh,
    RetryVisibleRange,
    ToggleSidebar,
    /// Undo and redo replay a confirmed record through the normal worker commands.
    Undo,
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

    /// Runs an event action on the event of the open Details.
    pub(super) fn details_event_action(
        &mut self,
        action: impl FnOnce(String) -> UserAction,
    ) -> Option<AppCommand> {
        let Some(event) = self.details_event_ref().cloned() else {
            self.set_error("Event no longer exists");
            return None;
        };
        self.execute_action(action(event.id))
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

    /// Runs one action and gives the command for the worker, if the action needs one.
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
            UserAction::QuickAdd => self.begin_quick_add(),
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
                // The palette below shows all commands again when the date jump closes.
                if let Some(Modal::Palette(palette)) = self.modal_mut() {
                    palette.query.clear();
                }
                self.enter_modal(Modal::DateJump(String::new()));
            }
            UserAction::GoToDate(date) => {
                self.agenda_anchor = AgendaAnchor::Selection;
                self.active_date = date;
                self.clear_event_selection();
                self.reset_timeline_viewport_if_needed();
                self.close_all_modals();
                self.set_notice(format!("Loading {}…", date.format("%B %Y")));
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
            UserAction::ToggleSidebar => self.toggle_sidebar(),
            UserAction::Undo => return self.execute_history(true).map(AppCommand::from),
            UserAction::Redo => return self.execute_history(false).map(AppCommand::from),
        }
        None
    }
}
