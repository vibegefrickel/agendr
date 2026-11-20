//! The fields of the event editor: their order, their visibility and their display text.

use super::EventForm;
use crate::{
    app::recurrence_editor::{RecurrenceEditorState, RecurrenceEndMode, WeekdayCursor},
    model::{CalendarInfo, EventSpan, RecurrenceFrequency},
};

/// One row of the event editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormField {
    /// The event title.
    Title,
    /// The calendar that holds the event.
    Calendar,
    /// The start date and time.
    Start,
    /// The end date and time.
    End,
    /// The switch for an event without clock times.
    AllDay,
    /// The place of the event.
    Location,
    /// The free text notes of the event.
    Notes,
    /// The link of the event.
    Url,
    /// The alerts before the start.
    Alarms,
    /// The repeat rule of the event.
    Recurrence,
    /// The step between two repeats, for example every 2 weeks.
    RecurrenceInterval,
    /// The weekdays of a weekly repeat.
    Weekdays,
    /// The way that the repeat ends.
    RecurrenceEnds,
    /// The last day of the repeat.
    RecurrenceEndDate,
    /// The number of repeats before the repeat ends.
    RecurrenceOccurrences,
    /// The time zone of the start and the end.
    TimeZone,
    /// The state that other people see for the time, busy or free.
    Availability,
    /// The question for the part of a repeat series that a change touches.
    Scope,
}

impl FormField {
    /// The rows of the form in display order. The scope comes from its own question, not a row.
    pub const ALL: [Self; 17] = [
        Self::Title,
        Self::Calendar,
        Self::Start,
        Self::End,
        Self::AllDay,
        Self::Location,
        Self::Notes,
        Self::Url,
        Self::Alarms,
        Self::Recurrence,
        Self::RecurrenceInterval,
        Self::Weekdays,
        Self::RecurrenceEnds,
        Self::RecurrenceEndDate,
        Self::RecurrenceOccurrences,
        Self::TimeZone,
        Self::Availability,
    ];

    /// Gives the label of the row.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Calendar => "Calendar",
            Self::Start => "Start",
            Self::End => "End",
            Self::AllDay => "All day",
            Self::Location => "Location",
            Self::Notes => "Notes",
            Self::Url => "URL",
            Self::Alarms => "Alerts",
            Self::Recurrence => "Repeat",
            Self::RecurrenceInterval => "Interval",
            Self::Weekdays => "Days",
            Self::RecurrenceEnds => "Ends",
            Self::RecurrenceEndDate => "End date",
            Self::RecurrenceOccurrences => "Occurrences",
            Self::TimeZone => "Time zone",
            Self::Availability => "Availability",
            Self::Scope => "Edit scope",
        }
    }
}

impl EventForm {
    /// Gives the selected field.
    pub fn field(&self) -> FormField {
        self.visible_fields()
            .get(self.selected)
            .copied()
            .unwrap_or(FormField::Title)
    }

    /// Gives the rows that the recurrence state needs. The rest stays hidden.
    pub fn visible_fields(&self) -> Vec<FormField> {
        let mut fields = FormField::ALL.to_vec();
        let is_structured = matches!(self.recurrence, RecurrenceEditorState::Structured(_));
        if !is_structured {
            fields.retain(|field| *field != FormField::RecurrenceInterval);
        }
        let weekly = matches!(&self.recurrence, RecurrenceEditorState::Structured(data) if data.rule.frequency == RecurrenceFrequency::Weekly);
        if !weekly {
            fields.retain(|field| *field != FormField::Weekdays);
        }
        match &self.recurrence {
            RecurrenceEditorState::Structured(data) => match data.end_mode {
                RecurrenceEndMode::Never | RecurrenceEndMode::InvalidExisting => {
                    fields.retain(|field| {
                        !matches!(
                            field,
                            FormField::RecurrenceEndDate | FormField::RecurrenceOccurrences
                        )
                    });
                }
                RecurrenceEndMode::OnDate => {
                    fields.retain(|field| *field != FormField::RecurrenceOccurrences);
                }
                RecurrenceEndMode::AfterOccurrences => {
                    fields.retain(|field| *field != FormField::RecurrenceEndDate);
                }
            },
            RecurrenceEditorState::None | RecurrenceEditorState::Unsupported { .. } => {
                fields.retain(|field| {
                    !matches!(
                        field,
                        FormField::RecurrenceEnds
                            | FormField::RecurrenceEndDate
                            | FormField::RecurrenceOccurrences
                    )
                });
            }
        }
        fields
    }

    /// Keeps the selection on a row after a change hides rows.
    pub(in crate::app) fn normalize_cursor(&mut self) {
        self.selected = self
            .selected
            .min(self.visible_fields().len().saturating_sub(1));
    }

    /// Selects the next row and wraps at the end.
    pub fn next_field(&mut self) {
        let len = self.visible_fields().len();
        if len > 0 {
            self.selected = (self.selected + 1) % len;
        }
    }

    /// Selects the previous row and wraps at the start.
    pub fn previous_field(&mut self) {
        let len = self.visible_fields().len();
        if len > 0 {
            self.selected = (self.selected + len - 1) % len;
        }
    }

    /// Tells whether the selected row changes its value with the arrow keys and Space.
    pub fn is_toggle(&self) -> bool {
        matches!(
            self.field(),
            FormField::Calendar
                | FormField::AllDay
                | FormField::Availability
                | FormField::Recurrence
                | FormField::RecurrenceInterval
                | FormField::RecurrenceEnds
        )
    }

    /// Gives the text of the selected field.
    pub fn value(&self, calendars: &[CalendarInfo]) -> String {
        self.value_of(self.field(), calendars)
    }

    /// Gives the text of any field, so that the renderer needs no copy of the form per row.
    pub fn value_of(&self, field: FormField, calendars: &[CalendarInfo]) -> String {
        match field {
            FormField::Title => self.title.text().to_owned(),
            FormField::Calendar => calendars
                .get(self.calendar_index)
                .map_or_default(|calendar| calendar.title.clone()),
            FormField::Start => self.start.text().to_owned(),
            FormField::End => self.end.text().to_owned(),
            FormField::AllDay => if self.all_day { "yes" } else { "no" }.into(),
            FormField::Location => self.location.text().to_owned(),
            FormField::Notes => self.notes.text().to_owned(),
            FormField::Url => self.url.text().to_owned(),
            // No key reaches the alarms of a read-only form, so its row shows no key hint.
            FormField::Alarms if self.is_read_only() => {
                self.alarm_state.list_in_timezone(self.time_zone.text())
            }
            FormField::Alarms => self.alarm_state.display_in_timezone(self.time_zone.text()),
            FormField::Recurrence => self.recurrence.picker_label().into(),
            FormField::RecurrenceInterval => match &self.recurrence {
                RecurrenceEditorState::Structured(data) => data.rule.interval.to_string(),
                RecurrenceEditorState::None => "—".into(),
                RecurrenceEditorState::Unsupported { .. } => "protected".into(),
            },
            FormField::Weekdays => self.weekday_display(),
            FormField::RecurrenceEnds
            | FormField::RecurrenceEndDate
            | FormField::RecurrenceOccurrences => self.recurrence_end_value(field),
            FormField::TimeZone => self.time_zone.text().to_owned(),
            FormField::Availability => self.availability.to_string(),
            FormField::Scope => match self.span {
                EventSpan::ThisEvent => "this event",
                EventSpan::FutureEvents => "this and future events",
            }
            .into(),
        }
    }

    /// Gives the text of the three end rows of a structured rule. Other rules show nothing.
    fn recurrence_end_value(&self, field: FormField) -> String {
        let RecurrenceEditorState::Structured(data) = &self.recurrence else {
            return String::new();
        };
        match field {
            FormField::RecurrenceEnds => match data.end_mode {
                RecurrenceEndMode::Never => "Never",
                RecurrenceEndMode::OnDate => "On date",
                RecurrenceEndMode::AfterOccurrences => "After occurrences",
                RecurrenceEndMode::InvalidExisting => "Existing condition is invalid",
            }
            .into(),
            FormField::RecurrenceEndDate => data.end_date_buffer.text().to_owned(),
            FormField::RecurrenceOccurrences => data.occurrence_count_buffer.text().to_owned(),
            _ => String::new(),
        }
    }

    /// Gives the weekday row: `>` marks the cursor, brackets mark the selected days.
    fn weekday_display(&self) -> String {
        WeekdayCursor::ALL
            .iter()
            .map(|day| {
                let selected = self.weekday_selection.contains(day);
                let cursor = *day == self.weekday_cursor;
                format!(
                    "{}{}{}{}",
                    if cursor { ">" } else { " " },
                    if selected { "[" } else { "" },
                    match day {
                        WeekdayCursor::Monday => "Mon",
                        WeekdayCursor::Tuesday => "Tue",
                        WeekdayCursor::Wednesday => "Wed",
                        WeekdayCursor::Thursday => "Thu",
                        WeekdayCursor::Friday => "Fri",
                        WeekdayCursor::Saturday => "Sat",
                        WeekdayCursor::Sunday => "Sun",
                    },
                    if selected { "]" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
}
