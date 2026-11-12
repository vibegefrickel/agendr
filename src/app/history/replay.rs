//! The undo and redo steps: their target, their change and the reason that blocks them.

use crate::{
    app::{
        App,
        history::{PendingHistory, ReversibleEventDraft, UndoRecord},
        worker::EventMutation,
    },
    model::{Event, EventSpan},
};

/// The calendar and the existing event that one undo or redo step changes.
struct HistoryTarget<'a> {
    calendar_id: &'a str,
    /// The event that the step changes or deletes. A step that creates an event has none.
    event: Option<&'a Event>,
}

impl App {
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

    /// Builds the change that undoes or redoes `record`. `history_available_reason` first makes
    /// sure that the target and its calendar take the change.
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
    pub(in crate::app) fn execute_history(&mut self, undo: bool) -> Option<EventMutation> {
        if let Some(reason) = self.history_available_reason(undo) {
            self.set_error(reason);
            return None;
        }
        let record = self.history_stack_mut(undo).pop()?;
        let Some(command) = self.history_command(&record, undo) else {
            Self::push_history(self.history_stack_mut(undo), record);
            return None;
        };
        self.staged_history = Some(if undo {
            PendingHistory::Undo(record)
        } else {
            PendingHistory::Redo(record)
        });
        Some(command)
    }

    /// Tells why the top record cannot run. Its event is gone, it has no provider identity yet,
    /// or its calendar is read-only.
    fn history_unavailable_reason(&self, undo: bool) -> Option<&'static str> {
        let record = self.history_stack(undo).last()?;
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
    pub(in crate::app) fn history_available_reason(&self, undo: bool) -> Option<&'static str> {
        if self.staged_history.is_some() || !self.pending_history.is_empty() {
            return Some("A calendar change is still in progress");
        }
        if self.history_stack(undo).is_empty() {
            return Some(if undo {
                "Nothing to undo"
            } else {
                "Nothing to redo"
            });
        }
        self.history_unavailable_reason(undo)
    }
}
