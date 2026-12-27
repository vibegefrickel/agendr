//! The edits of the event editor: typed text, the arrow keys and the all-day switch.

use super::{
    EditorMode, EventForm, FormField,
    draft::{DATE_FORMAT, form_calendar_date, parse_local},
    weekday_selection,
};
use crate::{
    app::{
        Clock,
        alarm_editor::AlarmEditorState,
        recurrence_editor::{RecurrenceEditorState, RecurrenceEndMode, WeekdayCursor},
    },
    model::{Availability, CalendarInfo, RecurrenceFrequency, local_time},
};
use jiff::{civil::Date, tz::TimeZone};
use tuilibr::text_field::TextField;

impl EventForm {
    /// Gives the field that receives the typed keys. The end rows of a rule take text only in
    /// their end mode, and the alarm row takes text only in its text steps. A read-only form
    /// has no such field.
    pub(in crate::app) fn focused_text_field_mut(&mut self) -> Option<&mut TextField> {
        if self.is_read_only() {
            return None;
        }
        let field = self.field();
        match field {
            FormField::RecurrenceEndDate | FormField::RecurrenceOccurrences => {
                let RecurrenceEditorState::Structured(data) = &mut self.recurrence else {
                    return None;
                };
                match (field, data.end_mode) {
                    (FormField::RecurrenceEndDate, RecurrenceEndMode::OnDate) => {
                        Some(&mut data.end_date_buffer)
                    }
                    (FormField::RecurrenceOccurrences, RecurrenceEndMode::AfterOccurrences) => {
                        Some(&mut data.occurrence_count_buffer)
                    }
                    _ => None,
                }
            }
            FormField::Alarms => self.alarm_state.text_field_mut(),
            _ => self.text_mut(field),
        }
    }

    /// Gives the text of a row that takes typed text, so that the renderer can draw its cursor.
    /// The alarm row has its own text steps (`AlarmEditorState::text_input`).
    pub fn text_field(&self, field: FormField) -> Option<&TextField> {
        match (field, &self.recurrence) {
            (FormField::RecurrenceEndDate, RecurrenceEditorState::Structured(data))
                if data.end_mode == RecurrenceEndMode::OnDate =>
            {
                return Some(&data.end_date_buffer);
            }
            (FormField::RecurrenceOccurrences, RecurrenceEditorState::Structured(data))
                if data.end_mode == RecurrenceEndMode::AfterOccurrences =>
            {
                return Some(&data.occurrence_count_buffer);
            }
            _ => {}
        }
        match field {
            FormField::Title => Some(&self.title),
            FormField::Start => Some(&self.start),
            FormField::End => Some(&self.end),
            FormField::Location => Some(&self.location),
            FormField::Notes => Some(&self.notes),
            FormField::Url => Some(&self.url),
            FormField::TimeZone => Some(&self.time_zone),
            _ => None,
        }
    }

    /// Marks the form as changed after a text edit. The recurrence end rows parse their text
    /// again.
    pub(in crate::app) fn after_text_change(&mut self, clock: &Clock) {
        self.dirty = true;
        let field = self.field();
        let event_start = self.start_date_or_today(clock);
        if let RecurrenceEditorState::Structured(data) = &mut self.recurrence {
            match field {
                FormField::RecurrenceEndDate => data.refresh_end_date_validation(event_start),
                FormField::RecurrenceOccurrences => data.refresh_occurrence_count_validation(),
                _ => {}
            }
        }
    }

    /// If `field` is free text, gives its text.
    const fn text_mut(&mut self, field: FormField) -> Option<&mut TextField> {
        match field {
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

    /// Gives the date of the timed or the all-day start text. If the text does not parse,
    /// gives today.
    fn start_date_or_today(&self, clock: &Clock) -> Date {
        form_calendar_date(self.start.text()).unwrap_or_else(|| clock.today())
    }

    /// Changes the selected toggle by one step in `direction`. Text fields ignore it.
    pub fn adjust(&mut self, direction: i32, calendars: &[CalendarInfo], clock: &Clock) {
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
            FormField::AllDay => self.toggle_all_day(&clock.zone()),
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
    fn cycle_recurrence(&mut self, direction: i32, clock: &Clock) {
        let date = self.start_date_or_today(clock);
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
    fn toggle_all_day(&mut self, zone: &TimeZone) {
        self.all_day = !self.all_day;
        self.all_day_switched = !self.all_day_switched;
        self.switch_all_day_text(zone);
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
    /// all-day event starts at 09:00, because a timed event needs a time. `zone` is the zone of
    /// the timed text.
    fn switch_all_day_text(&mut self, zone: &TimeZone) {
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
                form_calendar_date(self.start.text()),
                self.last_date_of_timed_text(zone),
            ) {
                let (start, end) = (start.to_string(), end.to_string());
                if (start.as_str(), end.as_str()) != (self.start.text(), self.end.text()) {
                    let timed = (self.start.text().to_owned(), self.end.text().to_owned());
                    self.start = start.into();
                    self.end = end.into();
                    self.all_day_timed_backup = Some(timed);
                }
            }
        } else if let Some((start, end)) = self.all_day_timed_backup.take() {
            self.start = start.into();
            self.end = end.into();
        } else if let (Ok(start), Ok(end)) = (
            Date::strptime(DATE_FORMAT, self.start.text().trim()),
            Date::strptime(DATE_FORMAT, self.end.text().trim()),
        ) {
            self.start = format!("{start} 09:00").into();
            self.end = format!("{end} 10:00").into();
        }
    }

    /// Gives the last day of the timed text, so that an end at 00:00 adds no day.
    fn last_date_of_timed_text(&self, zone: &TimeZone) -> Option<Date> {
        match (
            parse_local(self.start.text(), zone),
            parse_local(self.end.text(), zone),
        ) {
            (Ok(start), Ok(end)) => Some(local_time::end_date(zone, start, end)),
            _ => form_calendar_date(self.end.text()),
        }
    }
}
