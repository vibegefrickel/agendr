//! The undo and redo history and the mutation sessions.

use crate::{
    app::{
        App,
        alarm_editor::AlarmEditorState,
        worker::{EventMutation, MutationEffect},
    },
    model::{AlarmMutation, Event, EventDraft, EventSpan, EventTimeInput, EventTimeMutation},
};

/// A provider-confirmed, safely reversible event mutation. Records are kept
/// deliberately small: recurring series operations are excluded because an
/// `EventKit` future-series mutation can split identities and has no atomic
/// reversal precondition.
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

/// Provider-neutral data needed to replay a non-recurring event update. The
/// typed time and alarm intents ensure all-day date identity and protected
/// alarms retain their existing safety rules during history operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReversibleEventDraft {
    draft: EventDraft,
    alarm_mutation: AlarmMutation,
    time_mutation: EventTimeMutation,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum PendingHistory {
    Initial(UndoRecord),
    Undo(UndoRecord),
    Redo(UndoRecord),
}

/// This is intentionally a small foundation, not an unbounded event log.
const UNDO_HISTORY_LIMIT: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutationState {
    Idle,
    Saving,
    Deleting,
    Failed,
}

impl App {
    /// Stages a reversible record when an event mutation enters the worker.
    /// The record is not visible to undo/redo until `MutationSucceeded`
    /// confirms the provider accepted that exact command. The session key lets
    /// each reply complete only its own record.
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

    fn reversible_event_draft(
        event: &Event,
        id: Option<String>,
        for_create: bool,
    ) -> Option<ReversibleEventDraft> {
        let (time, time_mutation) = if event.all_day {
            let (start_date, end_date_exclusive) = event.all_day_date_range()?;
            (
                // Updates retain the existing provider compatibility payload,
                // while `ReplaceAllDay` is the authoritative floating-date
                // mutation. Restoring a deletion is a create, so it uses the
                // typed dates instead; neither path rebuilds dates from
                // compatibility instants.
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

    fn history_event(&mut self, id: &str) -> Option<Event> {
        let event = self
            .snapshot
            .events
            .iter()
            .find(|event| event.id == id)
            .cloned();
        if event.is_none() {
            self.set_error("Event no longer exists");
        }
        event
    }

    fn history_calendar_is_writable(&mut self, calendar_id: &str) -> bool {
        let writable = self
            .calendar(calendar_id)
            .is_some_and(|calendar| calendar.is_writable);
        if !writable {
            self.set_error("This calendar is read-only");
        }
        writable
    }

    fn history_update_command(
        &mut self,
        event_id: &str,
        reversible: &ReversibleEventDraft,
    ) -> Option<EventMutation> {
        let event = self.history_event(event_id)?;
        if !self.history_calendar_is_writable(&event.calendar_id) {
            return None;
        }
        let mut draft = reversible.draft.clone();
        let provider_id = event.provider_id.clone()?;
        draft.id = Some(provider_id);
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
        let command = match (&record, undo) {
            (
                UndoRecord::Created {
                    created_event_id, ..
                },
                true,
            ) => self.history_event(created_event_id).and_then(|event| {
                self.history_calendar_is_writable(&event.calendar_id)
                    .then_some(EventMutation::Delete {
                        event_id: created_event_id.clone(),
                        span: EventSpan::ThisEvent,
                        recurrence_scope: None,
                    })
            }),
            (UndoRecord::Created { draft, .. }, false) => {
                if !self.history_calendar_is_writable(&draft.calendar_id) {
                    return None;
                }
                Some(EventMutation::Create {
                    event: draft.clone(),
                })
            }
            (
                UndoRecord::Updated {
                    event_id, before, ..
                },
                true,
            ) => self.history_update_command(event_id, before),
            (
                UndoRecord::Updated {
                    event_id, after, ..
                },
                false,
            ) => self.history_update_command(event_id, after),
            (UndoRecord::Deleted { deleted, .. }, true) => {
                if !self.history_calendar_is_writable(&deleted.draft.calendar_id) {
                    return None;
                }
                let mut draft = deleted.draft.clone();
                draft.id = None;
                Some(EventMutation::Create { event: draft })
            }
            (
                UndoRecord::Deleted {
                    restored_event_id, ..
                },
                false,
            ) => restored_event_id
                .as_deref()
                .and_then(|id| self.history_event(id))
                .and_then(|event| {
                    self.history_calendar_is_writable(&event.calendar_id)
                        .then_some(EventMutation::Delete {
                            event_id: event.id,
                            span: EventSpan::ThisEvent,
                            recurrence_scope: None,
                        })
                }),
        };
        let Some(command) = command else {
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

    fn history_unavailable_reason(&self, undo: bool) -> Option<&'static str> {
        let record = if undo {
            self.undo_stack.last()
        } else {
            self.redo_stack.last()
        }?;
        let calendar_id = match (record, undo) {
            (
                UndoRecord::Created {
                    created_event_id, ..
                },
                true,
            ) => {
                let Some(event) = self
                    .snapshot
                    .events
                    .iter()
                    .find(|event| event.id == *created_event_id)
                else {
                    return Some("Provider state changed; event no longer exists");
                };
                event.calendar_id.as_str()
            }
            (UndoRecord::Created { draft, .. }, false) => draft.calendar_id.as_str(),
            (UndoRecord::Updated { event_id, .. }, _) => {
                let Some(event) = self
                    .snapshot
                    .events
                    .iter()
                    .find(|event| event.id == *event_id)
                else {
                    return Some("Provider state changed; event no longer exists");
                };
                event.calendar_id.as_str()
            }
            (UndoRecord::Deleted { deleted, .. }, true) => deleted.draft.calendar_id.as_str(),
            (
                UndoRecord::Deleted {
                    restored_event_id, ..
                },
                false,
            ) => {
                let Some(id) = restored_event_id.as_deref() else {
                    return Some("Provider state changed; event no longer exists");
                };
                let Some(event) = self.snapshot.events.iter().find(|event| event.id == id) else {
                    return Some("Provider state changed; event no longer exists");
                };
                event.calendar_id.as_str()
            }
        };
        (!self
            .calendar(calendar_id)
            .is_some_and(|calendar| calendar.is_writable))
        .then_some("This calendar is read-only")
    }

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

    pub(super) fn fail_history(&mut self, session: u64) {
        match self.take_pending_history(session) {
            Some(PendingHistory::Undo(record)) => Self::push_history(&mut self.undo_stack, record),
            Some(PendingHistory::Redo(record)) => Self::push_history(&mut self.redo_stack, record),
            Some(PendingHistory::Initial(_)) | None => {}
        }
    }

    fn push_history(stack: &mut Vec<UndoRecord>, record: UndoRecord) {
        if stack.len() == UNDO_HISTORY_LIMIT {
            stack.remove(0);
        }
        stack.push(record);
    }

    pub(super) fn apply_mutation_success(&mut self, session: u64, effect: &MutationEffect) {
        self.complete_history(session, effect);
        self.mutation_state = MutationState::Idle;
        self.active_mutation_session = None;
        if matches!(effect, MutationEffect::Deleted { .. }) {
            self.interaction_context = None;
        } else {
            // The backend response is authoritative, including a concrete
            // EventKit exception ID produced by a recurring ThisEvent edit.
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

    pub(super) fn apply_mutation_failure(&mut self, session: u64, text: String) {
        self.fail_history(session);
        self.mutation_state = MutationState::Failed;
        self.active_mutation_session = None;
        self.set_error(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{
            AppCommand, Modal, QueryList, WorkerCommand,
            drag::EventMoveTarget,
            keys::UserAction,
            palette::PaletteCommand,
            test_support::{app_with_mock_events, dispatch_session, key},
            worker::WorkerUpdate,
        },
        model::{Alarm, RecurrenceMutationScope},
    };
    use chrono::{Duration, NaiveDate};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    #[tokio::test]
    async fn undo_history_is_committed_only_after_provider_confirmation() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        app.selected_event = app
            .visible_events()
            .iter()
            .position(|candidate| candidate.id == event.id)
            .unwrap();
        let command = app
            .execute_action(UserAction::MoveEvent {
                event_id: event.id.clone(),
                target: EventMoveTarget::Timed {
                    start: event.start + Duration::hours(1),
                    end: event.end + Duration::hours(1),
                },
            })
            .expect("a movable event must produce an update");
        let session = dispatch_session(&mut app, command);
        assert!(
            app.undo_stack.is_empty(),
            "unconfirmed work is not undoable"
        );

        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id.clone(),
                before_interval: (event.start, event.end),
                after_interval: (
                    event.start + Duration::hours(1),
                    event.end + Duration::hours(1),
                ),
                recurrence_scope: None,
            },
        });
        assert_eq!(app.undo_stack.len(), 1);
        assert!(app.redo_stack.is_empty());
        app.apply_update(WorkerUpdate::Snapshot(app.snapshot.clone()));
        assert_eq!(
            app.selected_event_ref().map(|event| event.id.as_str()),
            Some(event.id.as_str())
        );
        assert_eq!(
            app.undo_stack.len(),
            1,
            "authoritative refresh retains confirmed history"
        );

        let Some(AppCommand::Event(EventMutation::Update {
            event: draft,
            span,
            recurrence_scope: scope,
            alarms,
            time_mutation: mutation,
        })) = app.execute_action(UserAction::Undo)
        else {
            panic!("confirmed move must be reversible");
        };
        assert_eq!(draft.time.as_timed_range(), Some((event.start, event.end)));
        assert_eq!(span, EventSpan::ThisEvent);
        assert_eq!(scope, None);
        assert_eq!(alarms, AlarmMutation::Replace(event.alarms.clone()));
        assert_eq!(mutation, EventTimeMutation::ReplaceLegacy);

        let session = dispatch_session(
            &mut app,
            EventMutation::Update {
                event: draft,
                span,
                recurrence_scope: scope,
                alarms,
                time_mutation: mutation,
            },
        );
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id.clone(),
                before_interval: (
                    event.start + Duration::hours(1),
                    event.end + Duration::hours(1),
                ),
                after_interval: (event.start, event.end),
                recurrence_scope: None,
            },
        });
        assert!(app.undo_stack.is_empty());
        assert_eq!(app.redo_stack.len(), 1);

        let Some(AppCommand::Event(EventMutation::Update { event: draft, .. })) =
            app.execute_action(UserAction::Redo)
        else {
            panic!("confirmed undo must be redoable");
        };
        assert_eq!(
            draft.time.as_timed_range(),
            Some((
                event.start + Duration::hours(1),
                event.end + Duration::hours(1)
            ))
        );
        let session = dispatch_session(
            &mut app,
            EventMutation::Update {
                event: draft,
                span: EventSpan::ThisEvent,
                recurrence_scope: None,
                alarms: AlarmMutation::Replace(event.alarms.clone()),
                time_mutation: EventTimeMutation::ReplaceLegacy,
            },
        );
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id,
                before_interval: (event.start, event.end),
                after_interval: (
                    event.start + Duration::hours(1),
                    event.end + Duration::hours(1),
                ),
                recurrence_scope: None,
            },
        });
        assert_eq!(app.undo_stack.len(), 1);
        assert!(app.redo_stack.is_empty());
    }

    #[tokio::test]
    async fn undo_history_preserves_all_day_dates_and_protected_alarms() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter_mut()
            .find(|event| event.id == "mock-review")
            .unwrap();
        event.alarms = vec![Alarm {
            relative_seconds: None,
            absolute_date: Some(event.start),
            is_editable: false,
        }];
        let event = event.clone();
        let command = app
            .execute_action(UserAction::MoveEvent {
                event_id: event.id.clone(),
                target: EventMoveTarget::Timed {
                    start: event.start + Duration::hours(1),
                    end: event.end + Duration::hours(1),
                },
            })
            .unwrap();
        let session = dispatch_session(&mut app, command);
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id.clone(),
                before_interval: (event.start, event.end),
                after_interval: (
                    event.start + Duration::hours(1),
                    event.end + Duration::hours(1),
                ),
                recurrence_scope: None,
            },
        });
        let Some(AppCommand::Event(EventMutation::Update {
            alarms: AlarmMutation::Preserve,
            ..
        })) = app.execute_action(UserAction::Undo)
        else {
            panic!("undo must preserve protected alarms rather than rewrite them");
        };

        let (mut app, _) = app_with_mock_events().await;
        let mut all_day = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let all_day_start = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        all_day.id = "undo-trusted-all-day".into();
        all_day.calendar_id = "personal".into();
        all_day.all_day = true;
        all_day.all_day_start_date = Some(all_day_start);
        all_day.all_day_end_date_exclusive = Some(all_day_start + Duration::days(2));
        app.snapshot.events.push(all_day.clone());
        let delete = EventMutation::Delete {
            event_id: all_day.id.clone(),
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
        };
        let session = dispatch_session(&mut app, delete);
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Deleted {
                event_id: all_day.id.clone(),
                interval: (all_day.start, all_day.end),
                recurrence_scope: None,
            },
        });
        let Some(AppCommand::Event(EventMutation::Create { event: draft })) =
            app.execute_action(UserAction::Undo)
        else {
            panic!("a confirmed non-recurring deletion must be restorable");
        };
        assert_eq!(
            draft.time.as_all_day_range(),
            all_day.all_day_date_range(),
            "undo must restore floating all-day dates, never compatibility instants"
        );

        let (mut app, _) = app_with_mock_events().await;
        let mut all_day = app.snapshot.events[0].clone();
        let start_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        all_day.id = "undo-all-day-move".into();
        all_day.calendar_id = "personal".into();
        all_day.all_day = true;
        all_day.all_day_start_date = Some(start_date);
        all_day.all_day_end_date_exclusive = Some(start_date + Duration::days(2));
        all_day.has_recurrence = false;
        all_day.recurrence.clear();
        app.snapshot.events = vec![all_day.clone()];
        let moved = App::reversible_event_draft(&all_day, Some(all_day.id.clone()), false)
            .unwrap()
            .draft;
        let moved_start = start_date + Duration::days(3);
        let moved_end = moved_start + Duration::days(2);
        let move_command = EventMutation::Update {
            event: moved,
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            alarms: AlarmMutation::Preserve,
            time_mutation: EventTimeMutation::ReplaceAllDay {
                start_date: moved_start,
                end_date_exclusive: moved_end,
            },
        };
        let session = dispatch_session(&mut app, move_command);
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: all_day.id.clone(),
                before_interval: (all_day.start, all_day.end),
                after_interval: (all_day.start, all_day.end),
                recurrence_scope: None,
            },
        });
        assert_eq!(app.undo_stack.len(), 1);
        let Some(AppCommand::Event(EventMutation::Update {
            event: undo_draft,
            time_mutation:
                EventTimeMutation::ReplaceAllDay {
                    start_date: undo_start,
                    end_date_exclusive: undo_end,
                },
            ..
        })) = app.execute_action(UserAction::Undo)
        else {
            panic!("trusted all-day update must be reversible");
        };
        assert!(matches!(
            undo_draft.time,
            EventTimeInput::LegacyAllDayUnknown { .. }
        ));
        assert_eq!(
            (undo_start, undo_end),
            (start_date, start_date + Duration::days(2))
        );
    }

    #[tokio::test]
    async fn failed_and_recurring_mutations_do_not_create_unsafe_history() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let draft = App::reversible_event_draft(&event, None, true)
            .unwrap()
            .draft;
        let create = EventMutation::Create { event: draft };
        let session = dispatch_session(&mut app, create.clone());
        app.apply_update(WorkerUpdate::MutationFailed {
            session,
            error: "provider rejected create".into(),
        });
        assert!(app.undo_stack.is_empty());
        assert!(app.redo_stack.is_empty());

        let session = dispatch_session(&mut app, create.clone());
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Created {
                event_id: "provider-created".into(),
                interval: (event.start, event.end),
            },
        });
        let mut snapshot = app.snapshot.clone();
        let mut created = event.clone();
        created.id = "provider-created".into();
        created.has_recurrence = false;
        created.recurrence.clear();
        snapshot.events.push(created);
        app.apply_update(WorkerUpdate::Snapshot(snapshot));
        assert_eq!(app.undo_stack.len(), 1);
        // The provider-created identity is recorded only after success, so an
        // undo deletes the exact event instead of guessing from its title.
        let Some(AppCommand::Event(EventMutation::Delete {
            event_id: id,
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
        })) = app.execute_action(UserAction::Undo)
        else {
            panic!("a confirmed non-recurring create must be reversible");
        };
        assert_eq!(id, "provider-created");
        let session = dispatch_session(
            &mut app,
            EventMutation::Delete {
                event_id: id.clone(),
                span: EventSpan::ThisEvent,
                recurrence_scope: None,
            },
        );
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Deleted {
                event_id: id,
                interval: (event.start, event.end),
                recurrence_scope: None,
            },
        });
        assert!(matches!(
            app.execute_action(UserAction::Redo),
            Some(AppCommand::Event(EventMutation::Create { .. }))
        ));

        let (mut app, _) = app_with_mock_events().await;
        let recurring = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-standup")
            .unwrap()
            .clone();
        let update = EventMutation::Update {
            event: App::reversible_event_draft(&recurring, Some(recurring.id.clone()), false)
                .unwrap()
                .draft,
            span: EventSpan::FutureEvents,
            recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
            alarms: AlarmMutation::Preserve,
            time_mutation: EventTimeMutation::ReplaceLegacy,
        };
        let session = dispatch_session(&mut app, update);
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: recurring.id.clone(),
                before_interval: (recurring.start, recurring.end),
                after_interval: (recurring.start, recurring.end),
                recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
            },
        });
        assert!(
            app.undo_stack.is_empty(),
            "series/split scope is intentionally not reversible yet"
        );
    }

    #[tokio::test]
    async fn undo_history_is_bounded() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let draft = App::reversible_event_draft(&event, None, true)
            .unwrap()
            .draft;
        for index in 0..=UNDO_HISTORY_LIMIT {
            let command = EventMutation::Create {
                event: draft.clone(),
            };
            let session = dispatch_session(&mut app, command);
            app.apply_update(WorkerUpdate::MutationSucceeded {
                session,
                effect: MutationEffect::Created {
                    event_id: format!("history-{index}"),
                    interval: (event.start, event.end),
                },
            });
        }
        assert_eq!(app.undo_stack.len(), UNDO_HISTORY_LIMIT);
        assert!(matches!(
            app.undo_stack.first(),
            Some(UndoRecord::Created {
                created_event_id,
                ..
            }) if created_event_id == "history-1"
        ));
    }

    #[tokio::test]
    async fn pending_history_does_not_duplicate_and_new_successful_work_clears_redo() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let first = app
            .execute_action(UserAction::MoveEvent {
                event_id: event.id.clone(),
                target: EventMoveTarget::Timed {
                    start: event.start + Duration::hours(1),
                    end: event.end + Duration::hours(1),
                },
            })
            .unwrap();
        let WorkerCommand::MutateEvent { session, mutation } = app.dispatch(first) else {
            panic!("a move is an event change");
        };
        // A second note for the change in flight must not stage a second record.
        app.note_dispatched_mutation(session, &mutation);
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id.clone(),
                before_interval: (event.start, event.end),
                after_interval: (
                    event.start + Duration::hours(1),
                    event.end + Duration::hours(1),
                ),
                recurrence_scope: None,
            },
        });
        assert_eq!(app.undo_stack.len(), 1, "one request creates one record");

        let undo = app.execute_action(UserAction::Undo).unwrap();
        let session = dispatch_session(&mut app, undo);
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id.clone(),
                before_interval: (
                    event.start + Duration::hours(1),
                    event.end + Duration::hours(1),
                ),
                after_interval: (event.start, event.end),
                recurrence_scope: None,
            },
        });
        assert_eq!(app.redo_stack.len(), 1);

        let redo = app.execute_action(UserAction::Redo).unwrap();
        let session = dispatch_session(&mut app, redo);
        app.apply_update(WorkerUpdate::MutationFailed {
            session,
            error: "provider rejected redo".into(),
        });
        assert!(app.undo_stack.is_empty());
        assert_eq!(app.redo_stack.len(), 1, "failed redo must remain retryable");

        let second = app
            .execute_action(UserAction::MoveEvent {
                event_id: event.id.clone(),
                target: EventMoveTarget::Timed {
                    start: event.start + Duration::hours(2),
                    end: event.end + Duration::hours(2),
                },
            })
            .unwrap();
        let session = dispatch_session(&mut app, second);
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id,
                before_interval: (event.start, event.end),
                after_interval: (
                    event.start + Duration::hours(2),
                    event.end + Duration::hours(2),
                ),
                recurrence_scope: None,
            },
        });
        assert_eq!(app.undo_stack.len(), 1);
        assert!(app.redo_stack.is_empty());
    }

    #[tokio::test]
    async fn stale_or_read_only_history_is_retained_without_dispatching_an_inverse() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let command = app
            .execute_action(UserAction::MoveEvent {
                event_id: event.id.clone(),
                target: EventMoveTarget::Timed {
                    start: event.start + Duration::hours(1),
                    end: event.end + Duration::hours(1),
                },
            })
            .unwrap();
        let session = dispatch_session(&mut app, command);
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id.clone(),
                before_interval: (event.start, event.end),
                after_interval: (
                    event.start + Duration::hours(1),
                    event.end + Duration::hours(1),
                ),
                recurrence_scope: None,
            },
        });

        app.snapshot
            .events
            .retain(|candidate| candidate.id != event.id);
        assert!(app.execute_action(UserAction::Undo).is_none());
        assert_eq!(app.undo_stack.len(), 1, "stale history must not be popped");
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Provider state changed; event no longer exists")
        );

        app.snapshot.events.push(event.clone());
        app.snapshot
            .calendars
            .iter_mut()
            .find(|calendar| calendar.id == event.calendar_id)
            .unwrap()
            .is_writable = false;
        assert!(app.execute_action(UserAction::Undo).is_none());
        assert_eq!(
            app.undo_stack.len(),
            1,
            "permission failures retain history"
        );
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("This calendar is read-only")
        );
    }

    #[tokio::test]
    async fn undo_shortcut_and_palette_dispatch_the_existing_history_actions() {
        let (mut keyboard, _) = app_with_mock_events().await;
        let event = keyboard
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let command = keyboard
            .execute_action(UserAction::MoveEvent {
                event_id: event.id.clone(),
                target: EventMoveTarget::Timed {
                    start: event.start + Duration::hours(1),
                    end: event.end + Duration::hours(1),
                },
            })
            .unwrap();
        let session = dispatch_session(&mut keyboard, command);
        keyboard.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id.clone(),
                before_interval: (event.start, event.end),
                after_interval: (
                    event.start + Duration::hours(1),
                    event.end + Duration::hours(1),
                ),
                recurrence_scope: None,
            },
        });
        let undo = keyboard.handle_key(key('u'));
        assert!(matches!(
            undo.as_ref(),
            Some(AppCommand::Event(EventMutation::Update {
                span: EventSpan::ThisEvent,
                recurrence_scope: None,
                ..
            }))
        ));
        let session = dispatch_session(&mut keyboard, undo.unwrap());
        keyboard.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id.clone(),
                before_interval: (
                    event.start + Duration::hours(1),
                    event.end + Duration::hours(1),
                ),
                after_interval: (event.start, event.end),
                recurrence_scope: None,
            },
        });
        assert!(matches!(
            keyboard.handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL)),
            Some(AppCommand::Event(EventMutation::Update {
                span: EventSpan::ThisEvent,
                recurrence_scope: None,
                ..
            }))
        ));

        let (mut palette, _) = app_with_mock_events().await;
        let command = palette
            .execute_action(UserAction::MoveEvent {
                event_id: event.id.clone(),
                target: EventMoveTarget::Timed {
                    start: event.start + Duration::hours(1),
                    end: event.end + Duration::hours(1),
                },
            })
            .unwrap();
        let session = dispatch_session(&mut palette, command);
        palette.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id,
                before_interval: (event.start, event.end),
                after_interval: (
                    event.start + Duration::hours(1),
                    event.end + Duration::hours(1),
                ),
                recurrence_scope: None,
            },
        });
        let undo_entry = palette
            .palette_entries()
            .into_iter()
            .find(|entry| entry.command == PaletteCommand::Undo)
            .unwrap();
        assert!(undo_entry.enabled);
        assert!(matches!(
            palette.execute_palette(PaletteCommand::Undo),
            Some(AppCommand::Event(EventMutation::Update {
                span: EventSpan::ThisEvent,
                recurrence_scope: None,
                ..
            }))
        ));
    }

    #[tokio::test]
    async fn undo_controls_explain_unavailable_and_recurring_history_states() {
        let (mut app, _) = app_with_mock_events().await;
        let undo_entry = app
            .palette_entries()
            .into_iter()
            .find(|entry| entry.command == PaletteCommand::Undo)
            .unwrap();
        let redo_entry = app
            .palette_entries()
            .into_iter()
            .find(|entry| entry.command == PaletteCommand::Redo)
            .unwrap();
        assert!(!undo_entry.enabled);
        assert_eq!(undo_entry.unavailable_reason(), "Nothing to undo");
        assert!(!redo_entry.enabled);
        assert_eq!(redo_entry.unavailable_reason(), "Nothing to redo");
        assert!(app.handle_key(key('u')).is_none());
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Nothing to undo")
        );
        app.enter_modal(Modal::Palette(QueryList {
            query: "undo".into(),
            selected: 0,
        }));
        app.handle_palette(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Nothing to undo")
        );

        let recurring = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-standup")
            .unwrap()
            .clone();
        let update = EventMutation::Update {
            event: App::reversible_event_draft(&recurring, Some(recurring.id.clone()), false)
                .unwrap()
                .draft,
            span: EventSpan::FutureEvents,
            recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
            alarms: AlarmMutation::Preserve,
            time_mutation: EventTimeMutation::ReplaceLegacy,
        };
        let session = dispatch_session(&mut app, update);
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: recurring.id,
                before_interval: (recurring.start, recurring.end),
                after_interval: (recurring.start, recurring.end),
                recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
            },
        });
        let undo_entry = app
            .palette_entries()
            .into_iter()
            .find(|entry| entry.command == PaletteCommand::Undo)
            .unwrap();
        assert!(!undo_entry.enabled, "recurring changes must stay excluded");
        assert_eq!(undo_entry.unavailable_reason(), "Nothing to undo");
    }

    #[tokio::test]
    async fn undo_restores_the_exact_editable_alarm_collection() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter_mut()
            .find(|event| event.id == "mock-review")
            .unwrap();
        event.alarms = vec![Alarm {
            relative_seconds: Some(-15 * 60),
            absolute_date: None,
            is_editable: true,
        }];
        let event = event.clone();
        let command = app
            .execute_action(UserAction::MoveEvent {
                event_id: event.id.clone(),
                target: EventMoveTarget::Timed {
                    start: event.start + Duration::hours(1),
                    end: event.end + Duration::hours(1),
                },
            })
            .unwrap();
        let session = dispatch_session(&mut app, command);
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id,
                before_interval: (event.start, event.end),
                after_interval: (
                    event.start + Duration::hours(1),
                    event.end + Duration::hours(1),
                ),
                recurrence_scope: None,
            },
        });
        let Some(AppCommand::Event(EventMutation::Update {
            alarms: AlarmMutation::Replace(alarms),
            ..
        })) = app.execute_action(UserAction::Undo)
        else {
            panic!("editable alarm state must be restored exactly");
        };
        assert_eq!(alarms, event.alarms);
    }

    /// Moves `event` one hour later through the key path and gives the session of the move.
    fn move_one_hour_later(app: &mut App, event: &Event) -> u64 {
        let command = app
            .execute_action(UserAction::MoveEvent {
                event_id: event.id.clone(),
                target: EventMoveTarget::Timed {
                    start: event.start + Duration::hours(1),
                    end: event.end + Duration::hours(1),
                },
            })
            .expect("a movable event must produce an update");
        dispatch_session(app, command)
    }

    /// Gives the provider reply of a one-hour move of `event`.
    fn moved_one_hour_later(session: u64, event: &Event) -> WorkerUpdate {
        WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Updated {
                event_id: event.id.clone(),
                before_interval: (event.start, event.end),
                after_interval: (
                    event.start + Duration::hours(1),
                    event.end + Duration::hours(1),
                ),
                recurrence_scope: None,
            },
        }
    }

    #[tokio::test]
    async fn each_reply_completes_only_the_undo_record_of_its_own_session() {
        let (mut app, _) = app_with_mock_events().await;
        let find = |app: &App, id: &str| {
            app.snapshot
                .events
                .iter()
                .find(|event| event.id == id)
                .unwrap()
                .clone()
        };
        let first = find(&app, "mock-review");
        let second = find(&app, "mock-gym");
        let first_session = move_one_hour_later(&mut app, &first);
        let second_session = move_one_hour_later(&mut app, &second);

        app.apply_update(moved_one_hour_later(first_session, &first));
        app.apply_update(moved_one_hour_later(second_session, &second));
        assert_eq!(app.undo_stack.len(), 2, "each confirmed move is undoable");

        let Some(AppCommand::Event(EventMutation::Update { event: draft, .. })) =
            app.execute_action(UserAction::Undo)
        else {
            panic!("the second move must be reversible");
        };
        assert_eq!(draft.occurrence_id.as_deref(), Some(second.id.as_str()));
        assert_eq!(
            draft.time.as_timed_range(),
            Some((second.start, second.end)),
            "undo must restore the old state of the second event, not of the first"
        );
    }

    #[tokio::test]
    async fn a_move_reply_keeps_an_editor_that_opened_after_the_move() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let session = move_one_hour_later(&mut app, &event);
        app.begin_new_form();
        app.event_form_mut().unwrap().title = "New draft".into();

        app.apply_update(moved_one_hour_later(session, &event));
        assert_eq!(app.mode(), crate::app::Mode::Form);
        assert_eq!(app.event_form().unwrap().title, "New draft");
    }

    #[tokio::test]
    async fn a_save_reply_still_closes_the_editor_that_saved() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        app.begin_edit_event(event.clone());
        let command = app
            .handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .expect("an unchanged form still saves");
        let session = dispatch_session(&mut app, command);

        app.apply_update(moved_one_hour_later(session, &event));
        assert_eq!(app.mode(), crate::app::Mode::Normal);
    }
}
