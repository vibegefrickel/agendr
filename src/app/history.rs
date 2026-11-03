//! The undo and redo history and the mutation sessions.

use crate::{
    app::{
        App,
        alarm_editor::AlarmEditorState,
        worker::{EventMutation, MutationEffect},
    },
    model::{AlarmMutation, Event, EventDraft, EventSpan, EventTimeInput, EventTimeMutation},
};

/// A reversible event change that the provider confirmed. A series change has no record,
/// because an `EventKit` change of future events can split the series and has no exact reverse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UndoRecord {
    Created {
        draft: EventDraft,
        created_event_id: String,
    },
    Updated {
        event_id: String,
        before: Box<ReversibleEventDraft>,
        after: Box<ReversibleEventDraft>,
    },
    Deleted {
        deleted: ReversibleEventDraft,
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
    Idle,
    Saving,
    Deleting,
    Failed,
}

/// The calendar and the existing event that one undo or redo step changes.
struct HistoryTarget<'a> {
    calendar_id: &'a str,
    /// The event that the step changes or deletes. A step that creates an event has none.
    event: Option<&'a Event>,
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

    /// Builds the undo record of a mutation. Series changes have none, because they cannot be
    /// reversed safely.
    fn undo_record_for_mutation(&self, mutation: &EventMutation) -> Option<UndoRecord> {
        match mutation {
            EventMutation::Create { event: draft } if draft.recurrence.is_empty() => {
                Some(UndoRecord::Created {
                    draft: draft.clone(),
                    created_event_id: String::new(),
                })
            }
            EventMutation::Update {
                event: draft,
                span: EventSpan::ThisEvent,
                recurrence_scope: None,
                alarms: alarm_mutation,
                time_mutation,
            } => {
                let event = self
                    .snapshot
                    .events
                    .iter()
                    .find(|event| draft.id.as_deref() == Some(event.id.as_str()))?;
                if event.has_recurrence {
                    return None;
                }
                Some(UndoRecord::Updated {
                    event_id: event.id.clone(),
                    before: Box::new(Self::reversible_event_draft(
                        event,
                        Some(event.id.clone()),
                        false,
                    )?),
                    after: Box::new(ReversibleEventDraft {
                        draft: draft.clone(),
                        alarm_mutation: alarm_mutation.clone(),
                        time_mutation: time_mutation.clone(),
                    }),
                })
            }
            EventMutation::Delete {
                event_id: id,
                span: EventSpan::ThisEvent,
                recurrence_scope: None,
            } => {
                let event = self.snapshot.events.iter().find(|event| event.id == *id)?;
                if event.has_recurrence
                    || AlarmEditorState::from_existing(&event.alarms).is_protected()
                {
                    return None;
                }
                Some(UndoRecord::Deleted {
                    deleted: Self::reversible_event_draft(event, None, true)?,
                    restored_event_id: None,
                })
            }
            _ => None,
        }
    }

    /// Copies an event into a draft that replays it. `for_create` gives the draft that
    /// restores a deleted event.
    fn reversible_event_draft(
        event: &Event,
        id: Option<String>,
        for_create: bool,
    ) -> Option<ReversibleEventDraft> {
        let (time, time_mutation) = if event.all_day {
            let (start_date, end_date_exclusive) = event.all_day_date_range()?;
            (
                // An update keeps the legacy instants of the provider, and `ReplaceAllDay`
                // carries the dates. A restore is a create, so it uses the typed dates. No path
                // computes dates from the legacy instants.
                if for_create {
                    EventTimeInput::all_day(start_date, end_date_exclusive).ok()?
                } else {
                    EventTimeInput::legacy_all_day_unknown(event.start, event.end).ok()?
                },
                EventTimeMutation::ReplaceAllDay {
                    start_date,
                    end_date_exclusive,
                },
            )
        } else {
            (
                EventTimeInput::timed(event.start, event.end).ok()?,
                EventTimeMutation::ReplaceLegacy,
            )
        };
        let alarm_mutation = if AlarmEditorState::from_existing(&event.alarms).is_protected() {
            AlarmMutation::Preserve
        } else {
            AlarmMutation::Replace(event.alarms.clone())
        };
        Some(ReversibleEventDraft {
            draft: EventDraft {
                id,
                occurrence_id: Some(event.id.clone()),
                occurrence_start: Some(event.start),
                occurrence_calendar_id: Some(event.calendar_id.clone()),
                calendar_id: event.calendar_id.clone(),
                title: event.title.clone(),
                time,
                location: event.location.clone(),
                notes: event.notes.clone(),
                url: event.url.clone(),
                time_zone: event.draft_time_zone(),
                availability: event.availability,
                attendees: vec![],
                alarms: event.alarms.clone(),
                recurrence: event.recurrence.clone(),
            },
            alarm_mutation,
            time_mutation,
        })
    }

    /// Finds the target of one undo or redo step. `None` means that the event of the step is
    /// gone.
    fn history_target<'a>(
        &'a self,
        record: &'a UndoRecord,
        undo: bool,
    ) -> Option<HistoryTarget<'a>> {
        let event_id = match (record, undo) {
            (UndoRecord::Created { draft, .. }, false) => {
                return Some(HistoryTarget {
                    calendar_id: &draft.calendar_id,
                    event: None,
                });
            }
            (UndoRecord::Deleted { deleted, .. }, true) => {
                return Some(HistoryTarget {
                    calendar_id: &deleted.draft.calendar_id,
                    event: None,
                });
            }
            (
                UndoRecord::Created {
                    created_event_id, ..
                },
                true,
            ) => Some(created_event_id.as_str()),
            (UndoRecord::Updated { event_id, .. }, _) => Some(event_id.as_str()),
            (
                UndoRecord::Deleted {
                    restored_event_id, ..
                },
                false,
            ) => restored_event_id.as_deref(),
        }?;
        let event = self
            .snapshot
            .events
            .iter()
            .find(|event| event.id == event_id)?;
        Some(HistoryTarget {
            calendar_id: &event.calendar_id,
            event: Some(event),
        })
    }

    /// Builds the change that undoes or redoes `record`. `history_available_reason` checks the
    /// target and its calendar before.
    fn history_command(&self, record: &UndoRecord, undo: bool) -> Option<EventMutation> {
        let target = self.history_target(record, undo)?;
        match (record, undo) {
            (UndoRecord::Created { .. }, true) | (UndoRecord::Deleted { .. }, false) => {
                target.event.map(|event| EventMutation::Delete {
                    event_id: event.id.clone(),
                    span: EventSpan::ThisEvent,
                    recurrence_scope: None,
                })
            }
            (UndoRecord::Created { draft, .. }, false) => Some(EventMutation::Create {
                event: draft.clone(),
            }),
            (UndoRecord::Deleted { deleted, .. }, true) => {
                let mut draft = deleted.draft.clone();
                draft.id = None;
                Some(EventMutation::Create { event: draft })
            }
            (UndoRecord::Updated { before, .. }, true) => {
                Self::history_update(target.event?, before)
            }
            (UndoRecord::Updated { after, .. }, false) => {
                Self::history_update(target.event?, after)
            }
        }
    }

    /// Replays `reversible` on the current occurrence of `event`. An event without a provider
    /// identity gives `None`.
    fn history_update(event: &Event, reversible: &ReversibleEventDraft) -> Option<EventMutation> {
        let mut draft = reversible.draft.clone();
        draft.id = Some(event.provider_id.clone()?);
        draft.occurrence_id = Some(event.id.clone());
        draft.occurrence_start = Some(event.start);
        draft.occurrence_calendar_id = Some(event.calendar_id.clone());
        Some(EventMutation::Update {
            event: draft,
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            alarms: reversible.alarm_mutation.clone(),
            time_mutation: reversible.time_mutation.clone(),
        })
    }

    /// Gives the change that undoes or redoes the top record. A record that cannot run stays on
    /// its stack.
    pub(super) fn execute_history(&mut self, undo: bool) -> Option<EventMutation> {
        if let Some(reason) = self.history_available_reason(undo) {
            self.set_error(reason);
            return None;
        }
        let record = if undo {
            self.undo_stack.pop()?
        } else {
            self.redo_stack.pop()?
        };
        let Some(command) = self.history_command(&record, undo) else {
            if undo {
                Self::push_history(&mut self.undo_stack, record);
            } else {
                Self::push_history(&mut self.redo_stack, record);
            }
            return None;
        };
        self.staged_history = Some(if undo {
            PendingHistory::Undo(record)
        } else {
            PendingHistory::Redo(record)
        });
        Some(command)
    }

    /// Tells why the top record cannot run: its event is gone, its event has no provider
    /// identity yet, or its calendar is read-only.
    fn history_unavailable_reason(&self, undo: bool) -> Option<&'static str> {
        let record = if undo {
            self.undo_stack.last()
        } else {
            self.redo_stack.last()
        }?;
        let Some(target) = self.history_target(record, undo) else {
            return Some("Provider state changed; event no longer exists");
        };
        // An update needs the provider identity. A later refresh can give it, so the record stays.
        if matches!(record, UndoRecord::Updated { .. })
            && target
                .event
                .is_some_and(|event| event.provider_id.is_none())
        {
            return Some("Event has no provider identity yet. Refresh and try again");
        }
        (!self
            .calendar(target.calendar_id)
            .is_some_and(|calendar| calendar.is_writable))
        .then_some("This calendar is read-only")
    }

    /// Tells why undo or redo cannot run now. The palette shows the reason next to the command.
    pub(super) fn history_available_reason(&self, undo: bool) -> Option<&'static str> {
        if self.staged_history.is_some() || !self.pending_history.is_empty() {
            return Some("A calendar change is still in progress");
        }
        let stack_empty = if undo {
            self.undo_stack.is_empty()
        } else {
            self.redo_stack.is_empty()
        };
        if stack_empty {
            return Some(if undo {
                "Nothing to undo"
            } else {
                "Nothing to redo"
            });
        }
        self.history_unavailable_reason(undo)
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
        match (&mut record, effect) {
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
        if clears_redo {
            self.redo_stack.clear();
        }
        if push_to_undo {
            Self::push_history(&mut self.undo_stack, record);
        } else {
            Self::push_history(&mut self.redo_stack, record);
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

    /// Pushes a record. At the limit, the oldest record goes.
    fn push_history(stack: &mut Vec<UndoRecord>, record: UndoRecord) {
        if stack.len() == UNDO_HISTORY_LIMIT {
            stack.remove(0);
        }
        stack.push(record);
    }

    /// Applies the confirmed reply of the current event change.
    pub(super) fn apply_mutation_success(&mut self, session: u64, effect: &MutationEffect) {
        self.complete_history(session, effect);
        self.mutation_state = MutationState::Idle;
        self.active_mutation_session = None;
        if matches!(effect, MutationEffect::Deleted { .. }) {
            self.interaction_context = None;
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
        self.set_notice(effect.label());
    }

    /// Shows the error of the current event change and puts its undo or redo record back.
    pub(super) fn apply_mutation_failure(&mut self, session: u64, text: String) {
        self.fail_history(session);
        self.mutation_state = MutationState::Failed;
        self.active_mutation_session = None;
        self.set_error(text);
    }
}

#[cfg(test)]
mod tests;
