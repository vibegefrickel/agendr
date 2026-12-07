//! The details pane of the Calendar Manager: the in-place form of the selected calendar, its
//! keys, its save and the worker results of its changes.

use super::{
    CALENDAR_COLOR_CHOICES, CalendarAttribute, CalendarChange, CalendarManagerFocus,
    CalendarTextForm,
};
use crate::{
    app::{
        App, AppCommand, Modal, Mode,
        history::MutationState,
        text_input::{TextKey, text_key},
        worker::WorkerCommand,
    },
    model::{CalendarError, CalendarInfo},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tuilibr::text_field::TextField;

/// The editable row of the details pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarDetailsRow {
    /// The row for the calendar name.
    Name,
    /// The row for the calendar color.
    Color,
}

/// The name and the color of one calendar while the details pane has the focus.
#[derive(Debug, Clone)]
pub struct CalendarDetailsForm {
    /// The calendar id that the provider assigns.
    pub calendar_id: String,
    /// The name in the text field.
    pub name: TextField,
    /// The chosen color as `#RRGGBB`.
    pub color: String,
    /// The row with the key focus.
    pub row: CalendarDetailsRow,
    /// The name that the provider has. A change compares with it.
    saved_name: String,
    /// The color that the provider has. A change compares with it.
    saved_color: String,
    /// The sent changes that the worker did not confirm yet.
    pending: Vec<CalendarChange>,
    /// The unsaved-changes question chose to save: the confirmed save moves the focus to the list.
    leave_after_save: bool,
}

impl CalendarDetailsForm {
    /// Starts the form with the current name and color of `calendar`.
    pub fn new(calendar: &CalendarInfo) -> Self {
        Self {
            calendar_id: calendar.id.clone(),
            name: calendar.title.as_str().into(),
            color: calendar.color.to_ascii_uppercase(),
            row: CalendarDetailsRow::Name,
            saved_name: calendar.title.clone(),
            saved_color: calendar.color.to_ascii_uppercase(),
            pending: Vec::new(),
            leave_after_save: false,
        }
    }

    /// Tells whether the name differs from the saved name. The save trims the name, so outer
    /// spaces are no change.
    pub fn name_changed(&self) -> bool {
        self.name.text().trim() != self.saved_name.trim()
    }

    /// Tells whether the chosen color differs from the saved color.
    pub fn color_changed(&self) -> bool {
        !self.color.eq_ignore_ascii_case(&self.saved_color)
    }

    /// Tells whether a save has something to send.
    pub fn has_changes(&self) -> bool {
        self.name_changed() || self.color_changed()
    }

    /// Gives the name of the chosen color and its `#RRGGBB` text. A color outside the choices
    /// shows only its text.
    pub fn color_label(&self) -> String {
        CALENDAR_COLOR_CHOICES
            .iter()
            .find(|(_, hex)| hex.eq_ignore_ascii_case(&self.color))
            .map_or_else(
                || self.color.clone(),
                |(name, hex)| format!("{name}  {hex}"),
            )
    }

    /// Gives the colors that the Color row cycles. A saved color outside the choices comes
    /// first, so that the cycle can return to it.
    fn color_choices(&self) -> Vec<&str> {
        let saved_is_a_choice = CALENDAR_COLOR_CHOICES
            .iter()
            .any(|(_, hex)| hex.eq_ignore_ascii_case(&self.saved_color));
        (!saved_is_a_choice)
            .then_some(self.saved_color.as_str())
            .into_iter()
            .chain(CALENDAR_COLOR_CHOICES.iter().map(|(_, hex)| *hex))
            .collect()
    }

    /// Moves the color one choice forward or back and wraps at the ends.
    fn cycle_color(&mut self, forward: bool) {
        let choices = self.color_choices();
        let count = choices.len();
        let next = match choices
            .iter()
            .position(|hex| hex.eq_ignore_ascii_case(&self.color))
        {
            Some(index) if forward => (index + 1) % count,
            Some(index) => (index + count - 1) % count,
            None if forward => 0,
            None => count - 1,
        };
        if let Some(hex) = choices.get(next) {
            self.color = (*hex).to_owned();
        }
    }

    /// Gives one worker command per changed row, the name first.
    fn changes(&self) -> Result<Vec<(CalendarChange, WorkerCommand)>, String> {
        let rows = [
            (
                self.name_changed(),
                CalendarChange::Rename,
                CalendarAttribute::Title,
                self.name.text(),
            ),
            (
                self.color_changed(),
                CalendarChange::Color,
                CalendarAttribute::Color,
                self.color.as_str(),
            ),
        ];
        rows.into_iter()
            .filter(|(changed, ..)| *changed)
            .map(|(_, change, attribute, value)| {
                let form = CalendarTextForm {
                    calendar_id: self.calendar_id.clone(),
                    attribute,
                    value: value.into(),
                };
                form.to_command().map(|command| (change, command))
            })
            .collect()
    }

    /// Takes the confirmed value of `change` as the saved value. It tells whether the change
    /// was the last one that the form waited for.
    fn confirm(&mut self, change: CalendarChange, calendar: &CalendarInfo) -> bool {
        if !self.take_pending(change) {
            return false;
        }
        match change {
            CalendarChange::Rename => calendar.title.clone_into(&mut self.saved_name),
            CalendarChange::Color => self.saved_color = calendar.color.to_ascii_uppercase(),
            CalendarChange::Create | CalendarChange::Delete => {}
        }
        self.pending.is_empty()
    }

    /// Removes `change` from the sent changes. It tells whether the form waited for it.
    fn take_pending(&mut self, change: CalendarChange) -> bool {
        let Some(index) = self.pending.iter().position(|pending| *pending == change) else {
            return false;
        };
        self.pending.remove(index);
        true
    }
}

impl App {
    /// Gives the form of the details pane. The form stays below the unsaved-changes question.
    pub fn calendar_details(&self) -> Option<&CalendarDetailsForm> {
        self.modal_stack.iter().rev().find_map(|modal| match modal {
            Modal::CalendarManager(CalendarManagerFocus::Details(form)) => Some(&**form),
            _ => None,
        })
    }

    /// Gives the form of the details pane for a change.
    fn calendar_details_mut(&mut self) -> Option<&mut CalendarDetailsForm> {
        self.modal_stack
            .iter_mut()
            .rev()
            .find_map(|modal| match modal {
                Modal::CalendarManager(CalendarManagerFocus::Details(form)) => Some(&mut **form),
                _ => None,
            })
    }

    /// Moves the key focus to the details pane with a new form of the selected calendar.
    pub(crate) fn focus_calendar_details(&mut self) {
        let Some(calendar) = self.snapshot.calendars.get(self.selected_calendar) else {
            return;
        };
        let form = CalendarDetailsForm::new(calendar);
        if let Some(Modal::CalendarManager(focus)) = self.modal_mut() {
            *focus = CalendarManagerFocus::Details(Box::new(form));
            self.mutation_state = MutationState::Idle;
        }
    }

    /// Moves the key focus to the calendar list and drops the form of the details pane.
    pub(in crate::app) fn focus_calendar_list(&mut self) {
        if let Some(Modal::CalendarManager(focus)) = self.modal_mut() {
            *focus = CalendarManagerFocus::List;
        }
    }

    /// Leaves the details pane. A form with a change asks the unsaved-changes question first.
    pub(in crate::app) fn leave_calendar_details(&mut self) {
        if self
            .calendar_details()
            .is_some_and(CalendarDetailsForm::has_changes)
        {
            self.enter_modal(Modal::DiscardConfirm);
        } else {
            self.focus_calendar_list();
        }
    }

    /// Handles the details pane. The arrow keys move the row, and `Tab` leaves the pane.
    pub(in crate::app) fn handle_calendar_details(&mut self, key: KeyEvent) -> Option<AppCommand> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            return self.save_calendar_details();
        }
        let row = self.calendar_details()?.row;
        match key.code {
            KeyCode::Esc | KeyCode::Tab | KeyCode::BackTab => self.leave_calendar_details(),
            KeyCode::Up => self.select_calendar_details_row(CalendarDetailsRow::Name),
            KeyCode::Down => self.select_calendar_details_row(CalendarDetailsRow::Color),
            _ if row == CalendarDetailsRow::Name => self.edit_calendar_name(&key),
            _ => self.handle_calendar_color_key(key),
        }
        None
    }

    /// Handles the Color row. It has no text, so `j`, `k` and `h` act as in the list.
    fn handle_calendar_color_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('k') => self.select_calendar_details_row(CalendarDetailsRow::Name),
            KeyCode::Char('h') => self.leave_calendar_details(),
            KeyCode::Left => self.cycle_calendar_color(false),
            KeyCode::Right | KeyCode::Char(' ') => self.cycle_calendar_color(true),
            KeyCode::Char('?') => self.enter_modal(Modal::Help { scroll: 0 }),
            _ => {}
        }
    }

    /// Selects a row of the details pane.
    fn select_calendar_details_row(&mut self, row: CalendarDetailsRow) {
        if let Some(form) = self.calendar_details_mut() {
            form.row = row;
        }
    }

    /// Gives a key of the Name row to the shared text key map. A calendar that refuses a new
    /// name keeps its name, and the status line tells why.
    fn edit_calendar_name(&mut self, key: &KeyEvent) {
        let Some(message) = self.calendar_attribute_refusal(CalendarAttribute::Title) else {
            self.handle_text_key(key);
            return;
        };
        let edits = self.calendar_details().is_some_and(|form| {
            matches!(
                text_key(key, &mut form.name.clone()),
                Some(TextKey::OpenEditor | TextKey::Edited(true))
            )
        });
        if edits {
            self.set_error(message);
        }
    }

    /// Moves the color of the details pane to the next or the previous choice.
    fn cycle_calendar_color(&mut self, forward: bool) {
        if let Some(message) = self.calendar_attribute_refusal(CalendarAttribute::Color) {
            self.set_error(message);
            return;
        }
        if let Some(form) = self.calendar_details_mut() {
            form.cycle_color(forward);
        }
    }

    /// Gives the reason why the calendar of the details pane refuses a change of `attribute`.
    /// A calendar that allows the change gives `None`.
    fn calendar_attribute_refusal(&self, attribute: CalendarAttribute) -> Option<&'static str> {
        if !attribute.is_supported(&self.calendar_capabilities) {
            return Some(attribute.unsupported_message());
        }
        let calendar = self
            .calendar_details()
            .and_then(|form| self.calendar_index(&form.calendar_id))
            .and_then(|index| self.snapshot.calendars.get(index))?;
        (!calendar.permissions.can_modify_metadata).then(|| attribute.read_only_message())
    }

    /// Sends one worker command per changed row. A second `Ctrl-S` during a save does nothing.
    pub(in crate::app) fn save_calendar_details(&mut self) -> Option<AppCommand> {
        if self.mutation_state == MutationState::Saving {
            return None;
        }
        let form = self.calendar_details()?;
        if !form.has_changes() {
            self.set_notice("No changes to save");
            return None;
        }
        let changes = match form.changes() {
            Ok(changes) => changes,
            Err(error) => {
                self.set_error(error);
                return None;
            }
        };
        let (pending, commands): (Vec<_>, Vec<_>) = changes.into_iter().unzip();
        self.calendar_details_mut()?.pending = pending;
        self.mutation_state = MutationState::Saving;
        let command = match <[WorkerCommand; 1]>::try_from(commands) {
            Ok([command]) => command,
            Err(commands) => WorkerCommand::Sequence(commands),
        };
        Some(command.into())
    }

    /// Answers the unsaved-changes question of the details pane: save, or drop the changes and
    /// return to the list.
    pub(in crate::app) fn answer_calendar_details_question(
        &mut self,
        save: bool,
    ) -> Option<AppCommand> {
        if !save {
            self.focus_calendar_list();
            return None;
        }
        let command = self.save_calendar_details();
        if command.is_some()
            && let Some(form) = self.calendar_details_mut()
        {
            form.leave_after_save = true;
        }
        command
    }

    /// Takes a confirmed rename or color change into the form of the same calendar. After the
    /// last confirmed change, the save ends.
    pub(in crate::app) fn apply_calendar_details_success(
        &mut self,
        change: CalendarChange,
        calendar: &CalendarInfo,
    ) {
        self.pending_calendar_selection = Some(Some(calendar.id.clone()));
        let finished = self
            .calendar_details_mut()
            .filter(|form| form.calendar_id == calendar.id)
            .and_then(|form| {
                form.confirm(change, calendar)
                    .then_some(form.leave_after_save)
            });
        if let Some(leave) = finished {
            if self.mutation_state == MutationState::Saving {
                self.mutation_state = MutationState::Idle;
            }
            if leave && self.mode() == Mode::CalendarDetails {
                self.focus_calendar_list();
            }
        }
        // A failed part of the same save keeps its error in the status line.
        if self.mutation_state != MutationState::Failed {
            self.set_notice(change.success_message());
        }
    }

    /// Keeps the form of a failed rename or color change open for a retry.
    pub(in crate::app) fn apply_calendar_details_failure(
        &mut self,
        change: CalendarChange,
        error: &CalendarError,
    ) {
        let waited = self.calendar_details_mut().is_some_and(|form| {
            form.leave_after_save = false;
            form.take_pending(change)
        });
        if waited {
            self.mutation_state = MutationState::Failed;
        }
        self.set_error(change.error_message(error));
    }
}
