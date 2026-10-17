//! The Quick Add input. It parses one line of text into a new event.

use crate::{
    app::{
        App, AppCommand, Modal,
        alarm_editor::AlarmEditorState,
        event_form::{EditorMode, EventForm},
        history::MutationState,
        recurrence_editor::{RecurrenceEditorState, WeekdayCursor},
        worker::EventMutation,
    },
    model::{Availability, EventDraft, EventSpan, EventTimeInput, TimeZoneProvenance},
    quick_add::{self, QuickAddContext, QuickAddParseResult, QuickAddStatus},
};
use chrono::{Duration, Local};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::BTreeSet;

impl App {
    pub(super) fn begin_quick_add(&mut self) {
        self.mutation_state = MutationState::Idle;
        self.enter_modal(Modal::QuickAdd(String::new()));
    }

    /// Gives the parse result of the open Quick Add input, or of an empty input.
    pub fn quick_add_preview(&self) -> QuickAddParseResult {
        let input = match self.modal() {
            Some(Modal::QuickAdd(input)) => input.as_str(),
            _ => "",
        };
        quick_add::parse(
            input,
            QuickAddContext {
                reference: self.clock.now(),
                selected_date: self.active_date,
                event: &self.config.event,
                calendars: &self.snapshot.calendars,
            },
        )
    }

    pub(super) fn handle_quick_add(&mut self, key: KeyEvent) -> Option<AppCommand> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            if self.mutation_state == MutationState::Saving {
                return None;
            }
            let parsed = self.quick_add_preview();
            let Some(draft) = parsed.draft else {
                self.set_error(
                    parsed
                        .warnings
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "Quick Add needs more information".into()),
                );
                return None;
            };
            if parsed.status != QuickAddStatus::Ready {
                return None;
            }
            if !self
                .snapshot
                .calendars
                .iter()
                .find(|calendar| calendar.id == draft.calendar_id)
                .is_some_and(|calendar| calendar.permissions.can_create_events)
            {
                self.set_error("Calendar is read-only");
                return None;
            }
            self.mutation_state = MutationState::Saving;
            let event = EventDraft {
                id: None,
                occurrence_id: None,
                occurrence_start: None,
                occurrence_calendar_id: None,
                calendar_id: draft.calendar_id,
                title: draft.title,
                time: draft.time,
                location: draft.location,
                notes: draft.notes,
                url: String::new(),
                time_zone: iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into()),
                availability: Availability::Busy,
                attendees: vec![],
                alarms: draft.alarms,
                recurrence: draft.recurrence,
            };
            return Some(EventMutation::Create { event }.into());
        }
        if key.code == KeyCode::Char('e') && key.modifiers.contains(KeyModifiers::CONTROL) {
            let parsed = self.quick_add_preview();
            let Some(draft) = parsed.draft else {
                self.set_error("Fix Quick Add before editing details");
                return None;
            };
            let calendar_index = self
                .snapshot
                .calendars
                .iter()
                .position(|c| c.id == draft.calendar_id)?;
            let (start, end, all_day) = match draft.time {
                EventTimeInput::Timed { start, end } => (
                    start
                        .with_timezone(&Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string(),
                    end.with_timezone(&Local)
                        .format("%Y-%m-%d %H:%M")
                        .to_string(),
                    false,
                ),
                EventTimeInput::AllDay {
                    start_date,
                    end_date_exclusive,
                } => {
                    let inclusive_end = end_date_exclusive.checked_sub_signed(Duration::days(1))?;
                    (start_date.to_string(), inclusive_end.to_string(), true)
                }
                EventTimeInput::LegacyAllDayUnknown { .. } => {
                    self.set_error("Quick Add cannot edit a legacy all-day draft");
                    return None;
                }
            };
            self.replace_modal(Modal::Form(Box::new(EventForm {
                editor_mode: EditorMode::Create,
                id: None,
                occurrence_id: None,
                occurrence_start: None,
                occurrence_calendar_id: None,
                title: draft.title,
                calendar_index,
                start,
                end,
                all_day,
                location: draft.location,
                notes: draft.notes,
                url: String::new(),
                alarm_state: AlarmEditorState::from_existing(&draft.alarms),
                recurrence: RecurrenceEditorState::from_rules(&draft.recurrence),
                weekday_cursor: WeekdayCursor::Monday,
                weekday_selection: BTreeSet::new(),
                time_zone: iana_time_zone::get_timezone().unwrap_or_else(|_| "UTC".into()),
                time_zone_provenance: TimeZoneProvenance::ExplicitEvent,
                availability: Availability::Busy,
                span: EventSpan::ThisEvent,
                recurrence_scope: None,
                selected: 0,
                all_day_editor: None,
                create_all_day_timed_backup: None,
                dirty: true,
            })));
            return None;
        }
        match key.code {
            KeyCode::Esc => {
                self.leave_modal();
                self.mutation_state = MutationState::Idle;
            }
            KeyCode::Backspace => {
                if let Some(Modal::QuickAdd(input)) = self.modal_mut() {
                    input.pop();
                }
            }
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(Modal::QuickAdd(input)) = self.modal_mut() {
                    input.push(character);
                }
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{backend::CalendarBackend, config::Config, model::Snapshot};
    use chrono::NaiveDate;

    #[tokio::test]
    async fn quick_add_all_day_create_uses_the_typed_date_range() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                ..Snapshot::default()
            },
        );
        app.enter_modal(Modal::QuickAdd("Holiday 2026-09-10 all-day".into()));
        let Some(AppCommand::Event(EventMutation::Create { event: draft })) =
            app.handle_quick_add(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
        else {
            panic!("Quick Add must dispatch a create request");
        };
        assert_eq!(
            draft.time,
            EventTimeInput::AllDay {
                start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
                end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
            }
        );
        let created = backend.create_event(draft).await.unwrap();
        assert_eq!(
            created.all_day_date_range(),
            Some((
                NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
                NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
            ))
        );
    }
}
