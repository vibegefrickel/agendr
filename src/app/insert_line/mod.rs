//! The insert line in the App: one input line that creates an event on the active date.

use crate::{
    app::{
        App, AppCommand, Modal,
        alarm_editor::AlarmEditorState,
        event_form::{EventForm, timed_text},
        history::MutationState,
        worker::EventMutation,
    },
    insert_line::{
        self, InsertLineContext, InsertLineDraft, InsertLineParseResult, InsertLineStatus,
    },
    model::{Availability, EventDraft, EventTimeInput, local_time},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tuilibr::text_field::TextField;

impl App {
    /// Opens an empty insert line with an idle save state.
    pub(super) fn begin_insert_line(&mut self) {
        self.mutation_state = MutationState::Idle;
        self.enter_modal(Modal::InsertLine(TextField::default()));
    }

    /// Parses the open insert line or an empty input. The save and the editor read one result.
    pub fn parse_insert_line(&self) -> InsertLineParseResult {
        let input = match self.modal() {
            Some(Modal::InsertLine(input)) => input.text(),
            _ => "",
        };
        insert_line::parse(
            input,
            InsertLineContext {
                date: self.active_date,
                zone: &self.clock.zone(),
                event: &self.config.event,
                calendars: &self.snapshot.calendars,
                default_calendar_id: self.default_calendar().map(|calendar| calendar.id.as_str()),
            },
        )
    }

    /// Edits the insert line. `Enter` opens the full editor, `Ctrl-S` saves and `Esc` closes the
    /// line. Every other key goes to the text field, so `Ctrl-E` moves the cursor to the end.
    pub(super) fn handle_insert_line(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Enter => self.open_insert_line_editor(),
            KeyCode::Char('s') if control => return self.save_insert_line(),
            KeyCode::Esc => {
                self.leave_modal();
                self.mutation_state = MutationState::Idle;
            }
            _ => {
                self.handle_text_key(&key);
            }
        }
        None
    }

    /// Saves a ready line. Other lines show their first warning and stay open.
    fn save_insert_line(&mut self) -> Option<AppCommand> {
        if self.mutation_state == MutationState::Saving {
            return None;
        }
        let parsed = self.parse_insert_line();
        let (InsertLineStatus::Ready, Some(draft)) = (parsed.status, parsed.draft) else {
            self.set_error(
                parsed
                    .warnings
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| "The insert line is not complete".into()),
            );
            return None;
        };
        self.create_inserted_event(draft)
    }

    /// Gives the create command of a draft. The calendar can change after the parse, so the
    /// save reads its permission again.
    fn create_inserted_event(&mut self, draft: InsertLineDraft) -> Option<AppCommand> {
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
        // The default alarm of the full editor always passes the alarm rules.
        let alarms = new_event_alarms(&draft.time)
            .draft_alarms_and_mutation(false)
            .map_or_default(|(alarms, _)| alarms);
        let event = EventDraft {
            id: None,
            occurrence_id: None,
            occurrence_start: None,
            occurrence_calendar_id: None,
            calendar_id: draft.calendar_id,
            title: draft.title,
            time: draft.time,
            location: draft.location.unwrap_or_default(),
            notes: draft.notes.unwrap_or_default(),
            url: String::new(),
            time_zone: local_time::zone_name(&self.clock.zone()),
            availability: Availability::Busy,
            attendees: vec![],
            alarms,
            recurrence: draft.recurrence,
        };
        Some(EventMutation::Create { event }.into())
    }

    /// Replaces the insert line with the full editor that holds the parsed values. If the line
    /// has a problem, the editor still opens and the status line shows the first problem.
    fn open_insert_line_editor(&mut self) {
        // A save runs. An editor here saves the event a second time.
        if self.mutation_state == MutationState::Saving {
            return;
        }
        let parsed = self.parse_insert_line();
        let problem = (parsed.status != InsertLineStatus::Ready)
            .then(|| parsed.warnings.first().cloned())
            .flatten();
        // An unknown calendar falls back to the default calendar. The user can then pick the
        // calendar in the editor.
        let calendars = &self.snapshot.calendars;
        let default_id = self.default_calendar().map(|calendar| calendar.id.as_str());
        let calendar_index = parsed.draft.as_ref().and_then(|draft| {
            calendars
                .iter()
                .position(|calendar| calendar.id == draft.calendar_id)
                .or_else(|| {
                    let takes_events = |calendar: &crate::model::CalendarInfo| {
                        calendar.permissions.can_create_events
                    };
                    calendars
                        .iter()
                        .position(|calendar| {
                            takes_events(calendar) && Some(calendar.id.as_str()) == default_id
                        })
                        .or_else(|| calendars.iter().position(takes_events))
                })
        });
        let (Some(draft), Some(calendar_index)) = (parsed.draft, calendar_index) else {
            self.set_error(
                parsed
                    .warnings
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| "Fix the insert line before you open the editor".into()),
            );
            return;
        };
        let zone = self.clock.zone();
        let instants = draft.time.as_timed_range();
        let (start, end, all_day) = match &draft.time {
            EventTimeInput::Timed { start, end } => {
                (timed_text(*start, &zone), timed_text(*end, &zone), false)
            }
            EventTimeInput::AllDay {
                start_date,
                end_date_exclusive,
            } => {
                // Only `Date::MIN` has no predecessor, and the parser never gives it.
                let inclusive_end = end_date_exclusive.yesterday().unwrap_or(*start_date);
                (start_date.to_string(), inclusive_end.to_string(), true)
            }
            // The parser never gives a legacy draft.
            EventTimeInput::LegacyAllDayUnknown { .. } => return,
        };
        let form = EventForm {
            title: draft.title.into(),
            start: start.into(),
            end: end.into(),
            all_day,
            location: draft.location.unwrap_or_default().into(),
            notes: draft.notes.unwrap_or_default().into(),
            alarm_state: new_event_alarms(&draft.time),
            dirty: true,
            ..EventForm::new(
                calendar_index,
                &self.snapshot.calendars,
                self.active_date,
                0,
                self.config.event.default_duration_minutes,
                &self.clock,
            )
        }
        .with_recurrence(&draft.recurrence, &zone);
        let form = match instants {
            Some((start, end)) => form.with_opened_time(start, end),
            None => form,
        };
        self.replace_modal(Modal::Form(Box::new(form)));
        if let Some(problem) = problem {
            self.set_error(problem);
        }
    }
}

/// Gives the alarms of a new event. A timed event gets the default alarm of the full editor,
/// and an all-day event gets no alarm.
fn new_event_alarms(time: &EventTimeInput) -> AlarmEditorState {
    if matches!(time, EventTimeInput::Timed { .. }) {
        AlarmEditorState::new_event()
    } else {
        AlarmEditorState::from_existing(&[])
    }
}

#[cfg(test)]
mod tests;
