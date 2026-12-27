//! The undo and redo steps: their target, their change and the reason that blocks them.

use crate::{
    app::{
        App,
        history::{PendingHistory, ReversibleEventDraft, UndoRecord},
        worker::EventMutation,
    },
    model::{AlarmMutation, Event, EventDraft, EventSpan, EventTimeMutation},
};

/// The reason when the event of the top record is gone. Such a record can never run again.
const EVENT_GONE: &str = "Provider state changed; event no longer exists";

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
            (UndoRecord::Updated { before, after, .. }, true) => {
                Self::history_update(target.event?, before, after)
            }
            (UndoRecord::Updated { before, after, .. }, false) => {
                Self::history_update(target.event?, after, before)
            }
        }
    }

    /// Replays `wanted` on the current occurrence of `event`. Only the fields that differ from
    /// `other` change, so that an edit from another device to another field stays. An event
    /// without a provider identity gives `None`.
    fn history_update(
        event: &Event,
        wanted: &ReversibleEventDraft,
        other: &ReversibleEventDraft,
    ) -> Option<EventMutation> {
        let current = Self::reversible_event_draft(event, None, false)?;
        let (target, old) = (&wanted.draft, &other.draft);
        let pick = |changed: bool, from_record: &String, from_event: &String| {
            if changed { from_record } else { from_event }.clone()
        };
        // `Preserve` on either side means that the change kept the time.
        let preserved =
            [&wanted.time_mutation, &other.time_mutation].contains(&&EventTimeMutation::Preserve);
        let time_changed =
            !preserved && (target.time != old.time || wanted.time_mutation != other.time_mutation);
        // The helper writes the zone only with a time mutation, so a zone change sends one. The
        // time stays the current time, so that a move from another device stays.
        let zone_changed = !preserved && target.time_zone != old.time_zone;
        let alarms_changed =
            target.alarms != old.alarms || wanted.alarm_mutation != other.alarm_mutation;
        let draft = EventDraft {
            id: Some(event.provider_id.clone()?),
            occurrence_id: Some(event.id.clone()),
            occurrence_start: Some(event.start),
            occurrence_calendar_id: Some(event.calendar_id.clone()),
            calendar_id: pick(
                target.calendar_id != old.calendar_id,
                &target.calendar_id,
                &event.calendar_id,
            ),
            title: pick(target.title != old.title, &target.title, &event.title),
            time: if time_changed {
                &target.time
            } else {
                &current.draft.time
            }
            .clone(),
            location: pick(
                target.location != old.location,
                &target.location,
                &event.location,
            ),
            notes: pick(target.notes != old.notes, &target.notes, &event.notes),
            url: pick(target.url != old.url, &target.url, &event.url),
            time_zone: pick(
                target.time_zone != old.time_zone,
                &target.time_zone,
                &current.draft.time_zone,
            ),
            availability: if target.availability == old.availability {
                event.availability
            } else {
                target.availability
            },
            attendees: vec![],
            alarms: if alarms_changed {
                &target.alarms
            } else {
                &event.alarms
            }
            .clone(),
            recurrence: event.recurrence.clone(),
        };
        Some(EventMutation::Update {
            event: draft,
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            alarms: if alarms_changed {
                wanted.alarm_mutation.clone()
            } else {
                AlarmMutation::Preserve
            },
            time_mutation: if time_changed || zone_changed {
                wanted.time_mutation.clone()
            } else {
                EventTimeMutation::Preserve
            },
        })
    }

    /// Gives the change that undoes or redoes the top record. A record that cannot run now stays
    /// on its stack. A record of a gone event leaves it.
    pub(in crate::app) fn execute_history(&mut self, undo: bool) -> Option<EventMutation> {
        if let Some(reason) = self.history_available_reason(undo) {
            // A record of a gone event leaves the stack, so that the records below it can run.
            // Before the snapshot of the last change, a missing event can still arrive.
            if reason == EVENT_GONE && !self.event_change_is_pending() {
                self.history_stack_mut(undo).pop();
            }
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
            return Some(EVENT_GONE);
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

    /// Tells why undo or redo cannot run now. The status row shows the reason.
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
