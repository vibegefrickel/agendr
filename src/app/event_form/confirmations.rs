//! The delete confirmation and the scope question of a recurring event.

use super::{CHANGE_PENDING, EventForm};
use crate::{
    app::{App, AppCommand, Modal, Mode, drag::EventMoveTarget, worker::EventMutation},
    model::{Event, EventSpan, RecurrenceMutationScope},
};
use crossterm::event::KeyEvent;
use tuilibr::frame::Choice;

/// The change that waits for the scope of a recurring event.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecurrenceMutationAction {
    /// The editor saves a change of the event.
    Edit,
    /// The user deletes the event. `ask` is false after `:delete!`: no delete question follows.
    Delete {
        /// The delete question follows the scope question.
        ask: bool,
    },
    /// The user moves the event to the target.
    Move(EventMoveTarget),
}

/// The change of a recurring event that waits for its scope: this occurrence or the future ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurringMutation {
    /// The id of the recurring event.
    pub event_id: String,
    /// The change that waits for the scope.
    pub action: RecurrenceMutationAction,
}

impl RecurringMutation {
    /// Gives the mode of the scope question. A delete asks another title than an edit or a move.
    pub(in crate::app) const fn mode(&self) -> Mode {
        match self.action {
            RecurrenceMutationAction::Delete { .. } => Mode::RecurringDeleteScope,
            RecurrenceMutationAction::Edit | RecurrenceMutationAction::Move(_) => {
                Mode::RecurringEditScope
            }
        }
    }
}

/// The delete confirmation of one event. If a refresh changes the selected row while the
/// confirmation is open, the stable ID keeps the target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteFlow {
    /// The id of the event to delete.
    pub event_id: String,
    /// The answer of the scope question. Only a recurring event has one.
    pub recurrence_scope: Option<RecurrenceMutationScope>,
}

impl DeleteFlow {
    /// Gives the span of the delete. Only a recurring delete can cover the future events.
    pub const fn span(&self) -> EventSpan {
        match self.recurrence_scope {
            Some(RecurrenceMutationScope::FutureEvents) => EventSpan::FutureEvents,
            Some(RecurrenceMutationScope::ThisEvent) | None => EventSpan::ThisEvent,
        }
    }
}

/// Gives the mutation scope that matches the chosen span of a recurring event.
const fn recurrence_scope_for(span: EventSpan) -> RecurrenceMutationScope {
    match span {
        EventSpan::ThisEvent => RecurrenceMutationScope::ThisEvent,
        EventSpan::FutureEvents => RecurrenceMutationScope::FutureEvents,
    }
}

impl App {
    /// Asks before a delete, or deletes at once without `ask`. A recurring event asks for the
    /// scope first.
    pub(in crate::app) fn begin_delete_event(
        &mut self,
        event: Event,
        ask: bool,
    ) -> Option<AppCommand> {
        if self.event_change_is_pending() {
            self.set_notice(CHANGE_PENDING);
            return None;
        }
        if !self.require_writable_calendar(&event) {
            return None;
        }
        self.ensure_interaction_context(&event);
        if event.has_recurrence {
            self.ask_recurring_scope(event.id, RecurrenceMutationAction::Delete { ask });
            return None;
        }
        let flow = DeleteFlow {
            event_id: event.id,
            recurrence_scope: None,
        };
        if ask {
            self.enter_modal(Modal::Delete(flow));
            return None;
        }
        self.delete_now(flow)
    }

    /// Closes the questions and deletes the event of `flow`, if it still exists.
    fn delete_now(&mut self, flow: DeleteFlow) -> Option<AppCommand> {
        self.close_all_modals();
        if self
            .visible_events()
            .iter()
            .any(|event| event.id == flow.event_id)
        {
            return Some(
                EventMutation::Delete {
                    span: flow.span(),
                    event_id: flow.event_id,
                    recurrence_scope: flow.recurrence_scope,
                }
                .into(),
            );
        }
        self.set_error("Event no longer exists");
        None
    }

    /// Opens the scope question for `action` on the recurring event `event_id`.
    pub(super) fn ask_recurring_scope(
        &mut self,
        event_id: String,
        action: RecurrenceMutationAction,
    ) {
        self.enter_modal(Modal::RecurringScope(RecurringMutation {
            event_id,
            action,
        }));
    }

    /// Answers the delete confirmation. When the user answers yes, the event must still exist.
    pub(in crate::app) fn handle_delete(&mut self, key: KeyEvent) -> Option<AppCommand> {
        match self.question_choice(&key, &['q', 'n', 'N'])? {
            Choice::Cancel => self.cancel_event_question(),
            Choice::Picked(_) => {
                let Some(Modal::Delete(flow)) = self.modal().cloned() else {
                    return None;
                };
                return self.delete_now(flow);
            }
        }
        None
    }

    /// Answers the scope question: `1` for this event, `2` for this and the future events.
    pub(in crate::app) fn handle_recurring_scope(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let span = match self.question_choice(&key, &['q'])? {
            Choice::Cancel => {
                self.cancel_event_question();
                return None;
            }
            Choice::Picked(0) => EventSpan::ThisEvent,
            Choice::Picked(_) => EventSpan::FutureEvents,
        };
        let Some(Modal::RecurringScope(RecurringMutation { event_id, action })) =
            self.modal().cloned()
        else {
            return None;
        };
        let Some(event) = self
            .visible_events()
            .into_iter()
            .find(|event| event.id == event_id)
            .cloned()
        else {
            self.set_error("Event no longer exists");
            self.leave_modal();
            return None;
        };
        let recurrence_scope = recurrence_scope_for(span);
        match action {
            RecurrenceMutationAction::Edit => {
                let mut form = EventForm::from_event(&event, &self.snapshot.calendars, &self.clock);
                form.span = span;
                form.recurrence_scope = Some(recurrence_scope);
                self.replace_modal(Modal::Form(Box::new(form)));
            }
            RecurrenceMutationAction::Delete { ask } => {
                let flow = DeleteFlow {
                    event_id: event.id,
                    recurrence_scope: Some(recurrence_scope),
                };
                if !ask {
                    return self.delete_now(flow);
                }
                self.replace_modal(Modal::Delete(flow));
            }
            RecurrenceMutationAction::Move(target) => {
                self.leave_modal();
                return self.begin_move_event(event, target, Some(recurrence_scope));
            }
        }
        None
    }

    /// Closes a delete or scope question and returns to the occurrence in its source view.
    fn cancel_event_question(&mut self) {
        self.leave_modal();
        self.finish_interaction_return();
    }
}
