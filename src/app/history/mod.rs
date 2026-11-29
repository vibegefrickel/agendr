//! The undo and redo history and the mutation sessions.

use crate::{
    app::{
        App,
        worker::{EventMutation, MutationEffect},
    },
    model::{AlarmMutation, EventDraft, EventTimeMutation},
};

/// A reversible event change that the provider confirmed. A series change has no record. An
/// `EventKit` change of future events can split the series, so it has no exact reverse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoRecord {
    /// The user created an event.
    Created {
        /// The draft that creates the event again on redo.
        draft: EventDraft,
        /// The id that the provider gave to the new event.
        created_event_id: String,
    },
    /// The user changed an event.
    Updated {
        /// The id of the changed event.
        event_id: String,
        /// The event data before the change.
        before: Box<ReversibleEventDraft>,
        /// The event data after the change.
        after: Box<ReversibleEventDraft>,
    },
    /// The user deleted an event.
    Deleted {
        /// The event data before the delete.
        deleted: ReversibleEventDraft,
        /// The id of the event that an undo created again. It is `None` until then.
        restored_event_id: Option<String>,
    },
}

/// The data that replays a change of a single event. The typed time and alarm changes keep
/// the all-day dates and the protected alarms safe on undo and redo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReversibleEventDraft {
    draft: EventDraft,
    alarm_mutation: AlarmMutation,
    time_mutation: EventTimeMutation,
}

/// A record that waits for the reply of its session, and the stack that it goes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PendingHistory {
    Initial(UndoRecord),
    Undo(UndoRecord),
    Redo(UndoRecord),
}

/// The number of records per stack. The history is a short undo, not an event log.
const UNDO_HISTORY_LIMIT: usize = 20;

/// The state of the last event or calendar change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutationState {
    /// No change is in progress.
    Idle,
    /// The worker saves a change.
    Saving,
    /// The worker deletes an event.
    Deleting,
    /// The last change failed.
    Failed,
}

impl App {
    /// Stages the record of an event change that goes to the worker. Undo and redo see the
    /// record only after `MutationSucceeded` for its session.
    pub(super) fn note_dispatched_mutation(&mut self, session: u64, mutation: &EventMutation) {
        if self
            .pending_history
            .iter()
            .any(|(pending_session, _)| *pending_session == session)
        {
            return;
        }
        let pending = self.staged_history.take().or_else(|| {
            self.undo_record_for_mutation(mutation)
                .map(PendingHistory::Initial)
        });
        if let Some(pending) = pending {
            self.pending_history.push((session, pending));
        }
    }

    /// Takes the pending record of `session` out of the waiting list.
    fn take_pending_history(&mut self, session: u64) -> Option<PendingHistory> {
        let index = self
            .pending_history
            .iter()
            .position(|(pending_session, _)| *pending_session == session)?;
        Some(self.pending_history.remove(index).1)
    }

    /// Moves the record of a confirmed change to its stack, with the identities that the
    /// provider gave.
    pub(super) fn complete_history(&mut self, session: u64, effect: &MutationEffect) {
        let Some(pending) = self.take_pending_history(session) else {
            return;
        };
        let (mut record, push_to_undo, clears_redo) = match pending {
            PendingHistory::Initial(record) => (record, true, true),
            PendingHistory::Undo(record) => (record, false, false),
            PendingHistory::Redo(record) => (record, true, false),
        };
        Self::confirm_identities(&mut record, effect);
        if clears_redo {
            self.redo_stack.clear();
        }
        Self::push_history(self.history_stack_mut(push_to_undo), record);
    }

    /// Copies the identities that the provider gave into the record, so that a later step
    /// finds the changed event.
    fn confirm_identities(record: &mut UndoRecord, effect: &MutationEffect) {
        match (record, effect) {
            (
                UndoRecord::Created {
                    created_event_id, ..
                },
                MutationEffect::Created { event_id, .. },
            ) => {
                created_event_id.clone_from(event_id);
            }
            (
                UndoRecord::Updated {
                    event_id,
                    before,
                    after,
                },
                MutationEffect::Updated {
                    event_id: confirmed_id,
                    ..
                },
            ) => {
                event_id.clone_from(confirmed_id);
                before.draft.occurrence_id = Some(confirmed_id.clone());
                after.draft.occurrence_id = Some(confirmed_id.clone());
            }
            (
                UndoRecord::Deleted {
                    restored_event_id, ..
                },
                MutationEffect::Created { event_id, .. },
            ) => {
                *restored_event_id = Some(event_id.clone());
            }
            _ => {}
        }
    }

    /// Puts an undo or a redo record back after a failure. A failed new change has no record.
    pub(super) fn fail_history(&mut self, session: u64) {
        match self.take_pending_history(session) {
            Some(PendingHistory::Undo(record)) => Self::push_history(&mut self.undo_stack, record),
            Some(PendingHistory::Redo(record)) => Self::push_history(&mut self.redo_stack, record),
            Some(PendingHistory::Initial(_)) | None => {}
        }
    }

    /// Picks the stack of an undo or a redo step, so that both steps share one code path.
    fn history_stack(&self, undo: bool) -> &[UndoRecord] {
        if undo {
            &self.undo_stack
        } else {
            &self.redo_stack
        }
    }

    /// Picks the stack of an undo or a redo step for a change. Both steps share one code path.
    const fn history_stack_mut(&mut self, undo: bool) -> &mut Vec<UndoRecord> {
        if undo {
            &mut self.undo_stack
        } else {
            &mut self.redo_stack
        }
    }

    /// Pushes a record. At the limit, the oldest record goes.
    fn push_history(stack: &mut Vec<UndoRecord>, record: UndoRecord) {
        if stack.len() == UNDO_HISTORY_LIMIT {
            stack.remove(0);
        }
        stack.push(record);
    }

    /// Marks the current event change as saving. A notice of an older change belongs to that
    /// change and leaves the state of the newer one.
    pub(super) fn apply_mutation_saving(&mut self, session: u64) {
        if self.mutation_session_is_current(session) {
            self.mutation_state = MutationState::Saving;
        }
    }

    /// Applies the confirmed reply of an event change. The reply of an older change moves only
    /// its own undo record, because the UI tracks the newer change.
    pub(super) fn apply_mutation_success(&mut self, session: u64, effect: &MutationEffect) {
        self.complete_history(session, effect);
        if !self.mutation_session_is_current(session) {
            return;
        }
        self.mutation_state = MutationState::Idle;
        self.active_mutation_session = None;
        if matches!(effect, MutationEffect::Deleted { .. }) {
            // The deleted row is gone. A kept selection on it shows a false removal notice.
            self.interaction_context = None;
            self.clear_event_selection();
        } else {
            // The reply gives the identity to select. A ThisEvent change of a series gives the
            // identity of the new exception.
            self.pending_selection = Some(effect.event_id().to_owned());
        }
        // A confirmed change ends the editor that saved it, also below its discard question.
        // An editor that opened after the change stays open.
        if self.editor_mutation_session == Some(session) {
            self.close_all_modals();
            self.interaction_context = None;
        }
        if !self.keeps_stale_mutation_error() {
            self.set_notice(effect.label());
        }
    }

    /// Shows the error of an event change and puts its undo or redo record back. An older
    /// change keeps the saving state of the newer change, but its error shows, because the
    /// event of the older change goes back to its old time.
    pub(super) fn apply_mutation_failure(&mut self, session: u64, text: String) {
        self.fail_history(session);
        self.set_error(text);
        if self.mutation_session_is_current(session) {
            self.mutation_state = MutationState::Failed;
            self.active_mutation_session = None;
        } else {
            self.stale_mutation_error = self.status().cloned();
        }
    }

    /// Tells whether the error of an older change still shows. The success notice of the newer
    /// change then waits, so that the user sees why the older event went back.
    fn keeps_stale_mutation_error(&mut self) -> bool {
        let stale = self.stale_mutation_error.take();
        stale.is_some_and(|line| self.status() == Some(&line) && self.visible_message().is_some())
    }
}

mod record;
mod replay;

#[cfg(test)]
mod tests;
