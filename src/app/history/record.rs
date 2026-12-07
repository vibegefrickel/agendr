//! The undo record of a new event change.

use crate::{
    app::{
        App,
        alarm_editor::AlarmEditorState,
        history::{ReversibleEventDraft, UndoRecord},
        worker::EventMutation,
    },
    model::{AlarmMutation, Event, EventDraft, EventSpan, EventTimeInput, EventTimeMutation},
};

impl App {
    /// Builds the undo record of a mutation. A series change has none, because it has no exact
    /// reverse.
    pub(super) fn undo_record_for_mutation(&self, mutation: &EventMutation) -> Option<UndoRecord> {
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
                // A save that adds a repeat makes a series, and a series change has no record.
                if event.has_recurrence || !draft.recurrence.is_empty() {
                    return None;
                }
                let mut before =
                    Self::reversible_event_draft(event, Some(event.id.clone()), false)?;
                // A change that keeps the alarms gets an undo that keeps them too. A replace
                // writes new plain alarms and drops the sound, the email and the provider id.
                if *alarm_mutation == AlarmMutation::Preserve {
                    before.alarm_mutation = AlarmMutation::Preserve;
                }
                Some(UndoRecord::Updated {
                    event_id: event.id.clone(),
                    before: Box::new(before),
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
                // A restore is a new private event: it has no organizer and no attendees.
                if event.has_recurrence
                    || event.organizer.is_some()
                    || !event.attendees.is_empty()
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
    pub(super) fn reversible_event_draft(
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
}
