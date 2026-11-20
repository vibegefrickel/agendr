//! The Calendar Manager: the focus of its two panes, the details form of the selected calendar,
//! and the create and the delete forms.

mod changes;
mod details;
mod handlers;

pub(super) use changes::CalendarChange;
pub use details::{CalendarDetailsForm, CalendarDetailsRow};

use crate::{
    app::worker::WorkerCommand,
    model::{
        CalendarCapabilities, CalendarSource, CreateCalendarRequest, RenameCalendarRequest,
        SetCalendarColorRequest,
    },
};
use tuilibr::text_field::TextField;

/// The pane of the Calendar Manager that has the key focus.
#[derive(Debug, Clone)]
pub enum CalendarManagerFocus {
    /// The calendar list.
    List,
    /// The details pane with the form of the selected calendar. The box keeps the modal small.
    Details(Box<CalendarDetailsForm>),
}

/// The colors that the Color row of the details pane cycles: one per chromatic slot of the
/// terminal theme, in the order of the slots. A calendar color outside this list stays the
/// first choice of its calendar.
const CALENDAR_COLOR_CHOICES: [(&str, &str); 12] = [
    ("Red", "#CC2222"),
    ("Light red", "#FF6666"),
    ("Yellow", "#CCCC22"),
    ("Light yellow", "#FFFF66"),
    ("Green", "#22CC22"),
    ("Light green", "#66FF66"),
    ("Cyan", "#22CCCC"),
    ("Light cyan", "#66FFFF"),
    ("Blue", "#2222CC"),
    ("Light blue", "#6666FF"),
    ("Magenta", "#CC22CC"),
    ("Light magenta", "#FF66FF"),
];

/// One row of the create form.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarFormField {
    /// The row for the calendar title.
    Title,
    /// The row for the calendar color.
    Color,
    /// The row for the calendar source.
    Source,
}

impl CalendarFormField {
    /// The rows of the create form in display order.
    pub const ALL: [Self; 3] = [Self::Title, Self::Color, Self::Source];

    /// Gives the label of the row.
    pub const fn label(self) -> &'static str {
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
    /// The title text of the new calendar.
    pub title: TextField,
    /// The color text of the new calendar in `#RRGGBB` form.
    pub color: TextField,
    /// The index of the chosen source in the list of sources. `None` means no choice yet.
    pub source_index: Option<usize>,
    /// The index of the selected row in `CalendarFormField::ALL`.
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
    pub const fn field(&self) -> CalendarFormField {
        CalendarFormField::ALL[self.selected]
    }

    /// Selects the next row and wraps at the end.
    pub const fn next_field(&mut self) {
        self.selected = (self.selected + 1) % CalendarFormField::ALL.len();
    }

    /// Selects the previous row and wraps at the start.
    pub const fn previous_field(&mut self) {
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
    pub const fn text_field(&self, field: CalendarFormField) -> Option<&TextField> {
        match field {
            CalendarFormField::Title => Some(&self.title),
            CalendarFormField::Color => Some(&self.color),
            CalendarFormField::Source => None,
        }
    }

    /// Gives the text row that receives the typed keys. The source row is a choice.
    pub(in crate::app) const fn focused_text_field_mut(&mut self) -> Option<&mut TextField> {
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

/// Shares the `#RRGGBB` check between the create form and the color of the details pane.
fn is_hex_color(color: &str) -> bool {
    crate::model::parse_hex_color(color).is_some()
}

/// The calendar attribute that one worker command of the details pane changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarAttribute {
    /// The title of the calendar.
    Title,
    /// The color of the calendar.
    Color,
}

impl CalendarAttribute {
    /// Tells whether the backend can change this attribute at all.
    const fn is_supported(self, capabilities: &CalendarCapabilities) -> bool {
        match self {
            Self::Title => capabilities.can_update,
            Self::Color => capabilities.can_change_color,
        }
    }

    /// Gives the error for a backend that cannot change this attribute.
    const fn unsupported_message(self) -> &'static str {
        match self {
            Self::Title => "Calendar renaming is not supported",
            Self::Color => "Calendar color changes are not supported",
        }
    }

    /// Gives the error for a calendar whose metadata is read-only.
    const fn read_only_message(self) -> &'static str {
        match self {
            Self::Title => "This calendar's metadata cannot be modified",
            Self::Color => "Calendar metadata is read-only",
        }
    }
}

/// One changed attribute of one calendar. The details pane makes one per changed row.
#[derive(Debug, Clone)]
pub struct CalendarTextForm {
    /// The calendar id that `EventKit` assigns.
    pub calendar_id: String,
    /// The attribute that the value changes.
    pub attribute: CalendarAttribute,
    /// The title or the color text.
    pub value: TextField,
}

impl CalendarTextForm {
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
    /// The calendar id that `EventKit` assigns.
    pub calendar_id: String,
    /// The title of the calendar, for the question text.
    pub title: String,
}

#[cfg(test)]
mod tests;
