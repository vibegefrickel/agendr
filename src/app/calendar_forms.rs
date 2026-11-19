//! The calendar manager and its create, rename, color and delete forms.

mod changes;
mod handlers;

pub(super) use changes::CalendarChange;

use crate::{
    app::{Mode, worker::WorkerCommand},
    model::{
        CalendarCapabilities, CalendarInfo, CalendarSource, CreateCalendarRequest,
        RenameCalendarRequest, SetCalendarColorRequest,
    },
    text_field::TextField,
};

/// One row of the create form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarFormField {
    Title,
    Color,
    Source,
}

impl CalendarFormField {
    /// The rows of the create form in display order.
    pub const ALL: [Self; 3] = [Self::Title, Self::Color, Self::Source];

    /// Gives the label of the row.
    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Color => "Color",
            Self::Source => "Source",
        }
    }
}

/// The create form of a calendar.
#[derive(Debug, Clone)]
pub struct CalendarForm {
    pub title: TextField,
    pub color: TextField,
    pub source_index: Option<usize>,
    pub selected: usize,
}

impl Default for CalendarForm {
    fn default() -> Self {
        Self::new()
    }
}

impl CalendarForm {
    /// Gives an empty form with the default color.
    pub fn new() -> Self {
        Self {
            title: TextField::default(),
            color: "#5E9EFF".into(),
            // The user must choose the source. A preselected source can put the calendar into
            // an account that the user did not mean.
            source_index: None,
            selected: 0,
        }
    }

    /// Gives the selected row.
    pub fn field(&self) -> CalendarFormField {
        CalendarFormField::ALL[self.selected]
    }

    /// Selects the next row and wraps at the end.
    pub fn next_field(&mut self) {
        self.selected = (self.selected + 1) % CalendarFormField::ALL.len();
    }

    /// Selects the previous row and wraps at the start.
    pub fn previous_field(&mut self) {
        self.selected =
            (self.selected + CalendarFormField::ALL.len() - 1) % CalendarFormField::ALL.len();
    }

    /// Tells whether the selected row is the source choice. The arrow keys change that row.
    pub fn is_choice(&self) -> bool {
        self.field() == CalendarFormField::Source
    }

    /// Gives the text of the selected field.
    pub fn value(&self, sources: &[CalendarSource]) -> String {
        self.value_of(self.field(), sources)
    }

    /// Gives the text of any field, so that the renderer needs no copy of the form per row.
    pub fn value_of(&self, field: CalendarFormField, sources: &[CalendarSource]) -> String {
        match field {
            CalendarFormField::Title => self.title.text().to_owned(),
            CalendarFormField::Color => self.color.text().to_owned(),
            CalendarFormField::Source => self
                .source_index
                .and_then(|index| sources.get(index))
                .map_or_else(
                    || "Select a source".into(),
                    |source| format!("{} ({})", source.title, source.source_type),
                ),
        }
    }

    /// Gives the text of a text row, so that the renderer can draw its cursor. The source row
    /// is a choice.
    pub fn text_field(&self, field: CalendarFormField) -> Option<&TextField> {
        match field {
            CalendarFormField::Title => Some(&self.title),
            CalendarFormField::Color => Some(&self.color),
            CalendarFormField::Source => None,
        }
    }

    /// Gives the text row that receives the typed keys. The source row is a choice.
    pub(in crate::app) fn focused_text_field_mut(&mut self) -> Option<&mut TextField> {
        match self.field() {
            CalendarFormField::Title => Some(&mut self.title),
            CalendarFormField::Color => Some(&mut self.color),
            CalendarFormField::Source => None,
        }
    }

    /// Moves the source choice by one step. The first step without a choice selects the first
    /// source, or the last source for a step back.
    pub fn adjust(&mut self, direction: i32, sources: &[CalendarSource]) {
        if !self.is_choice() || sources.is_empty() {
            return;
        }
        let last = sources.len() - 1;
        self.source_index = Some(match (self.source_index, direction < 0) {
            (None, true) => last,
            (None, false) => 0,
            (Some(current), true) => (current + last) % sources.len(),
            (Some(current), false) => (current + 1) % sources.len(),
        });
    }

    /// Makes sure that the form is complete and gives the create request.
    pub fn to_request(&self, sources: &[CalendarSource]) -> Result<CreateCalendarRequest, String> {
        if self.title.text().trim().is_empty() {
            return Err("Calendar title is required".into());
        }
        if !is_hex_color(self.color.text()) {
            return Err("Calendar color must use #RRGGBB".into());
        }
        let source = self
            .source_index
            .and_then(|index| sources.get(index))
            .ok_or("Select a calendar source")?;
        Ok(CreateCalendarRequest {
            title: self.title.text().trim().into(),
            color: self.color.text().to_owned(),
            source_id: source.id.clone(),
        })
    }
}

/// Shares the `#RRGGBB` check between the create and the color forms.
fn is_hex_color(color: &str) -> bool {
    crate::model::parse_hex_color(color).is_some()
}

/// The calendar attribute that a one-line calendar form edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarAttribute {
    Title,
    Color,
}

impl CalendarAttribute {
    /// Gives the mode of the form that edits this attribute.
    pub fn mode(self) -> Mode {
        match self {
            Self::Title => Mode::CalendarRename,
            Self::Color => Mode::CalendarColor,
        }
    }

    /// Tells whether the backend can change this attribute at all.
    fn is_supported(self, capabilities: &CalendarCapabilities) -> bool {
        match self {
            Self::Title => capabilities.can_update,
            Self::Color => capabilities.can_change_color,
        }
    }

    /// Gives the error for a calendar whose metadata is read-only.
    fn read_only_message(self) -> &'static str {
        match self {
            Self::Title => "This calendar's metadata cannot be modified",
            Self::Color => "Calendar metadata is read-only",
        }
    }
}

/// The rename and the color form: one text value of one calendar.
#[derive(Debug, Clone)]
pub struct CalendarTextForm {
    pub calendar_id: String,
    pub attribute: CalendarAttribute,
    /// The title or the color text.
    pub value: TextField,
}

impl CalendarTextForm {
    /// Starts the form with the current value of the calendar.
    pub fn new(calendar: &CalendarInfo, attribute: CalendarAttribute) -> Self {
        Self {
            calendar_id: calendar.id.clone(),
            attribute,
            value: match attribute {
                CalendarAttribute::Title => calendar.title.as_str(),
                CalendarAttribute::Color => calendar.color.as_str(),
            }
            .into(),
        }
    }

    /// Makes sure that the value is valid and gives the worker command that changes the calendar.
    pub fn to_command(&self) -> Result<WorkerCommand, String> {
        let calendar_id = self.calendar_id.clone();
        match self.attribute {
            CalendarAttribute::Title => {
                if self.value.text().trim().is_empty() {
                    return Err("Calendar title is required".into());
                }
                Ok(WorkerCommand::RenameCalendar(RenameCalendarRequest {
                    calendar_id,
                    title: self.value.text().trim().into(),
                }))
            }
            CalendarAttribute::Color => {
                if !is_hex_color(self.value.text()) {
                    return Err("Calendar color must use #RRGGBB".into());
                }
                Ok(WorkerCommand::SetCalendarColor(SetCalendarColorRequest {
                    calendar_id,
                    color: self.value.text().to_ascii_uppercase(),
                }))
            }
        }
    }
}

/// The delete question of one calendar. The stable ID keeps the target while it is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarDeleteConfirmation {
    pub calendar_id: String,
    pub title: String,
}

#[cfg(test)]
mod tests;
