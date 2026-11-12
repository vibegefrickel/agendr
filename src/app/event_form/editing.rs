//! The edits of the event editor: typed text, the arrow keys and the all-day switch.

use super::{
    EditorMode, EventForm, FormField,
    draft::{DATE_FORMAT, TIMED_FORMAT, form_calendar_date, parse_local},
    weekday_selection,
};
use crate::{
    app::{
        Clock,
        alarm_editor::AlarmEditorState,
        recurrence_editor::{RecurrenceEditorState, RecurrenceEndMode, WeekdayCursor},
    },
    model::{Availability, CalendarInfo, RecurrenceFrequency},
};
use chrono::{Datelike, NaiveDate, NaiveDateTime};

impl EventForm {
    /// Types `character` into the selected field. If the field takes text, gives true.
    pub fn push(&mut self, character: char, clock: Clock) -> bool {
        self.edit_text(clock, |text| text.push(character))
    }

    /// Deletes the last character of the selected field. If the field takes text, gives true.
    pub fn backspace(&mut self, clock: Clock) -> bool {
        self.edit_text(clock, |text| {
            text.pop();
        })
    }

    /// Applies one text edit to the selected field. After the edit, the form makes sure again
    /// that the recurrence end rows are valid.
    fn edit_text(&mut self, clock: Clock, edit: impl Fn(&mut String)) -> bool {
        match self.field() {
            FormField::RecurrenceEndDate => {
                let event_start = self.start_date_or_today(clock);
                if let RecurrenceEditorState::Structured(data) = &mut self.recurrence
                    && data.end_mode == RecurrenceEndMode::OnDate
                {
                    edit(&mut data.end_date_buffer);
                    data.refresh_end_date_validation(event_start);
                }
                true
            }
            FormField::RecurrenceOccurrences => {
                if let RecurrenceEditorState::Structured(data) = &mut self.recurrence
                    && data.end_mode == RecurrenceEndMode::AfterOccurrences
                {
                    edit(&mut data.occurrence_count_buffer);
                    data.refresh_occurrence_count_validation();
                }
                true
            }
            _ => self.text_mut().map(edit).is_some(),
        }
    }

    /// If the selected field is free text, gives its text.
    fn text_mut(&mut self) -> Option<&mut String> {
        match self.field() {
            FormField::Title => Some(&mut self.title),
            FormField::Start => Some(&mut self.start),
            FormField::End => Some(&mut self.end),
            FormField::Location => Some(&mut self.location),
            FormField::Notes => Some(&mut self.notes),
            FormField::Url => Some(&mut self.url),
            FormField::TimeZone => Some(&mut self.time_zone),
            _ => None,
        }
    }

    /// Gives the start date of the timed text in the zone of `clock`. If the text does not
    /// parse, gives today.
    fn start_date_or_today(&self, clock: Clock) -> NaiveDate {
        let zone = clock.zone();
        parse_local(&self.start, zone).map_or_else(
            |_| clock.today(),
            |date| date.with_timezone(&zone).date_naive(),
        )
    }

    /// Changes the selected toggle by one step in `direction`. Text fields ignore it.
    pub fn adjust(&mut self, direction: i32, calendars: &[CalendarInfo], clock: Clock) {
        match self.field() {
            FormField::Calendar if !calendars.is_empty() => {
                // Read-only calendars take no events, so the cycle skips them.
                for _ in 0..calendars.len() {
                    self.calendar_index = if direction < 0 {
                        (self.calendar_index + calendars.len() - 1) % calendars.len()
                    } else {
                        (self.calendar_index + 1) % calendars.len()
                    };
                    if calendars[self.calendar_index].is_writable {
                        break;
                    }
                }
            }
            FormField::AllDay => self.toggle_all_day(),
            FormField::Availability => self.cycle_availability(direction),
            FormField::Recurrence => self.cycle_recurrence(direction, clock),
            FormField::RecurrenceInterval => {
                if let RecurrenceEditorState::Structured(data) = &mut self.recurrence {
                    data.rule.interval = if direction < 0 {
                        data.rule.interval.saturating_sub(1).max(1)
                    } else {
                        data.rule.interval.saturating_add(1)
                    };
                }
            }
            FormField::RecurrenceEnds => {
                if let RecurrenceEditorState::Structured(data) = &mut self.recurrence {
                    data.cycle_end_mode(direction);
                    self.normalize_cursor();
                }
            }
            FormField::Weekdays => self.weekday_cursor = self.weekday_cursor.move_by(direction),
            // The scope question before the edit sets the scope. The form only shows it.
            _ => {}
        }
    }

    /// Moves the availability around the ring of the four editable values. Any other value
    /// starts again at Busy.
    fn cycle_availability(&mut self, direction: i32) {
        let ring = [
            Availability::Busy,
            Availability::Free,
            Availability::Tentative,
            Availability::Unavailable,
        ];
        let step = if direction < 0 { ring.len() - 1 } else { 1 };
        self.availability = ring
            .iter()
            .position(|value| *value == self.availability)
            .map_or(Availability::Busy, |index| {
                ring[(index + step) % ring.len()]
            });
    }

    /// Moves to the next repeat preset. A weekly preset selects the weekday of the start date.
    fn cycle_recurrence(&mut self, direction: i32, clock: Clock) {
        let date = NaiveDateTime::parse_from_str(&self.start, TIMED_FORMAT)
            .map_or_else(|_| clock.today(), |value| value.date());
        self.recurrence.cycle_mode(direction, date);
        if let RecurrenceEditorState::Structured(data) = &self.recurrence {
            if data.rule.frequency == RecurrenceFrequency::Weekly {
                self.weekday_selection = weekday_selection(&data.rule.days_of_week);
                self.weekday_cursor = self
                    .weekday_selection
                    .iter()
                    .next()
                    .copied()
                    .unwrap_or_else(|| WeekdayCursor::from_weekday(date.weekday()));
            } else {
                self.weekday_selection.clear();
            }
        }
        self.normalize_cursor();
    }

    /// Selects or clears the weekday under the cursor.
    pub(super) fn toggle_weekday(&mut self) {
        if !self.weekday_selection.insert(self.weekday_cursor) {
            self.weekday_selection.remove(&self.weekday_cursor);
        }
    }

    /// Switches the all-day value. The text and the alarm state follow, so that a switch back
    /// gives the values of the user again.
    fn toggle_all_day(&mut self) {
        self.all_day = !self.all_day;
        self.all_day_switched = !self.all_day_switched;
        self.switch_all_day_text();
        if !self.all_day {
            if let Some(alarm_state) = self.all_day_alarm_backup.take() {
                self.alarm_state = alarm_state;
            }
        } else if self.alarm_state.has_relative_alarm() {
            // A relative alarm counts from midnight on an all-day event. Absolute alarms stay.
            let replacement = if self.id.is_some() {
                AlarmEditorState::ProtectedExisting
            } else {
                AlarmEditorState::from_existing(&[])
            };
            self.all_day_alarm_backup = Some(std::mem::replace(&mut self.alarm_state, replacement));
        }
    }

    /// Turns the timed text into dates and back. Without a timed backup, the timed text of an
    /// all-day event starts at 09:00, because a timed event needs a time.
    fn switch_all_day_text(&mut self) {
        if self.all_day {
            // A legacy all-day event without trusted dates keeps its timed text, because its
            // save keeps the time.
            let legacy = !matches!(self.editor_mode, EditorMode::Create)
                && self.all_day_editor.is_none()
                && !self.all_day_switched;
            if legacy {
                return;
            }
            if let (Some(start), Some(end)) = (
                form_calendar_date(&self.start),
                form_calendar_date(&self.end),
            ) {
                let (start, end) = (start.to_string(), end.to_string());
                if (&start, &end) != (&self.start, &self.end) {
                    let timed = (
                        std::mem::replace(&mut self.start, start),
                        std::mem::replace(&mut self.end, end),
                    );
                    self.all_day_timed_backup = Some(timed);
                }
            }
        } else if let Some((start, end)) = self.all_day_timed_backup.take() {
            self.start = start;
            self.end = end;
        } else if let (Ok(start), Ok(end)) = (
            NaiveDate::parse_from_str(self.start.trim(), DATE_FORMAT),
            NaiveDate::parse_from_str(self.end.trim(), DATE_FORMAT),
        ) {
            self.start = format!("{start} 09:00");
            self.end = format!("{end} 10:00");
        }
    }
}
