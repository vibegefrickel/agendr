//! The keys of the calendar list, the calendar manager and its forms.

use super::{CalendarAttribute, CalendarDeleteConfirmation, CalendarForm, CalendarTextForm};
use crate::{
    app::{App, AppCommand, Modal, history::MutationState, worker::WorkerCommand},
    model::DeleteCalendarRequest,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    /// Handles the calendar list. Space and Enter show or hide the selected calendar.
    pub(in crate::app) fn handle_calendars(&mut self, key: KeyEvent) -> Option<AppCommand> {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_all_modals(),
            KeyCode::Char('c') => {
                self.sidebar_visible = false;
                self.close_all_modals();
            }
            KeyCode::Char('j') | KeyCode::Down => self.select_next_calendar(),
            KeyCode::Char('k') | KeyCode::Up => {
                self.selected_calendar = self.selected_calendar.saturating_sub(1);
            }
            KeyCode::Char(' ') | KeyCode::Enter => {
                if let Some(calendar) = self.snapshot.calendars.get_mut(self.selected_calendar) {
                    calendar.enabled = !calendar.enabled;
                    return Some(
                        WorkerCommand::SetCalendarEnabled(calendar.id.clone(), calendar.enabled)
                            .into(),
                    );
                }
            }
            _ => {}
        }
        None
    }

    /// Selects the next calendar and stops at the last one.
    fn select_next_calendar(&mut self) {
        if !self.snapshot.calendars.is_empty() {
            self.selected_calendar =
                (self.selected_calendar + 1).min(self.snapshot.calendars.len() - 1);
        }
    }

    /// Opens the calendar manager in place of every other overlay.
    pub(crate) fn open_calendar_manager(&mut self) {
        self.pending_prefix = None;
        self.sidebar_visible = false;
        self.selected_calendar = self
            .selected_calendar
            .min(self.snapshot.calendars.len().saturating_sub(1));
        self.reset_modals_to(Modal::CalendarManager);
    }

    /// Handles the calendar manager: the selection and the keys that open its forms.
    pub(in crate::app) fn handle_calendar_manager(&mut self, key: KeyEvent) -> Option<AppCommand> {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_all_modals(),
            KeyCode::Char('j') | KeyCode::Down => self.select_next_calendar(),
            KeyCode::Char('k') | KeyCode::Up => {
                self.selected_calendar = self.selected_calendar.saturating_sub(1);
            }
            KeyCode::Enter => self.enter_modal(Modal::CalendarManagerDetails),
            KeyCode::Char('c') if self.calendar_capabilities.can_create => {
                self.open_calendar_create();
            }
            KeyCode::Char('e') => self.open_calendar_edit(CalendarAttribute::Title),
            KeyCode::Char('C') => self.open_calendar_edit(CalendarAttribute::Color),
            KeyCode::Char('d') => self.open_calendar_delete_confirm(),
            KeyCode::Char('?') => self.enter_modal(Modal::Help { scroll: 0 }),
            _ => {}
        }
        None
    }

    /// Closes the details of the selected calendar.
    pub(in crate::app) fn handle_calendar_manager_details(
        &mut self,
        key: KeyEvent,
    ) -> Option<AppCommand> {
        if matches!(key.code, KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter) {
            self.leave_modal();
        }
        None
    }

    /// Closes a calendar form or confirmation and returns to the Calendar Manager.
    fn cancel_calendar_modal(&mut self) {
        self.leave_modal();
        self.mutation_state = MutationState::Idle;
    }

    /// Sends the command of a calendar form, or shows its error. A second Ctrl-S during a
    /// save does nothing.
    fn submit_calendar_form(
        &mut self,
        command: Result<WorkerCommand, String>,
    ) -> Option<AppCommand> {
        if self.mutation_state == MutationState::Saving {
            return None;
        }
        match command {
            Ok(command) => {
                self.mutation_state = MutationState::Saving;
                Some(command.into())
            }
            Err(error) => {
                self.set_error(error);
                None
            }
        }
    }

    /// Opens the create form. A calendar needs a source, so the form needs the source list.
    pub(super) fn open_calendar_create(&mut self) {
        if self.calendar_sources.is_empty() {
            self.set_error("Calendar sources are unavailable; refresh and try again");
            return;
        }
        self.mutation_state = MutationState::Idle;
        self.enter_modal(Modal::CalendarCreate(CalendarForm::new()));
    }

    /// Handles the create form. Ctrl-S sends the create request.
    pub(in crate::app) fn handle_calendar_create(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let Some(Modal::CalendarCreate(form)) = self.modal_stack.last_mut() else {
            return None;
        };
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            let command = form
                .to_request(&self.calendar_sources)
                .map(WorkerCommand::CreateCalendar);
            return self.submit_calendar_form(command);
        }
        match key.code {
            KeyCode::Esc => self.cancel_calendar_modal(),
            KeyCode::Tab | KeyCode::Down => form.next_field(),
            KeyCode::BackTab | KeyCode::Up => form.previous_field(),
            KeyCode::Left => form.adjust(-1, &self.calendar_sources),
            KeyCode::Right | KeyCode::Char(' ') if form.is_choice() => {
                form.adjust(1, &self.calendar_sources);
            }
            KeyCode::Backspace => form.backspace(),
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                form.push(character);
            }
            _ => {}
        }
        None
    }

    /// Opens the rename or the color form of the selected calendar.
    fn open_calendar_edit(&mut self, attribute: CalendarAttribute) {
        if !attribute.is_supported(&self.calendar_capabilities) {
            return;
        }
        let Some(calendar) = self.snapshot.calendars.get(self.selected_calendar) else {
            return;
        };
        if !calendar.permissions.can_modify_metadata {
            self.set_error(attribute.read_only_message());
            return;
        }
        let form = CalendarTextForm::new(calendar, attribute);
        self.mutation_state = MutationState::Idle;
        self.enter_modal(Modal::CalendarEdit(form));
    }

    /// Edits the one text field of the rename or the color form. Ctrl-S sends its request.
    pub(in crate::app) fn handle_calendar_edit(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let Some(Modal::CalendarEdit(form)) = self.modal_stack.last_mut() else {
            return None;
        };
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            let command = form.to_command();
            return self.submit_calendar_form(command);
        }
        match key.code {
            KeyCode::Esc => self.cancel_calendar_modal(),
            KeyCode::Backspace => {
                form.value.pop();
            }
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                form.value.push(character);
            }
            _ => {}
        }
        None
    }

    /// If the backend and the calendar allow a delete, asks the user before the delete of the
    /// selected calendar.
    fn open_calendar_delete_confirm(&mut self) {
        if !self.calendar_capabilities.can_delete {
            self.set_error("Calendar deletion is not supported");
            return;
        }
        let Some(calendar) = self.snapshot.calendars.get(self.selected_calendar) else {
            return;
        };
        if !calendar.permissions.can_delete {
            self.set_error("This calendar cannot be deleted");
            return;
        }
        let confirmation = CalendarDeleteConfirmation {
            calendar_id: calendar.id.clone(),
            title: calendar.title.clone(),
        };
        self.mutation_state = MutationState::Idle;
        self.enter_modal(Modal::CalendarDeleteConfirm(confirmation));
    }

    /// Answers the delete question. The keys do nothing while the delete runs.
    pub(in crate::app) fn handle_calendar_delete_confirm(
        &mut self,
        key: KeyEvent,
    ) -> Option<AppCommand> {
        if self.mutation_state == MutationState::Deleting {
            return None;
        }
        match key.code {
            KeyCode::Esc | KeyCode::Char('n' | 'q') => self.cancel_calendar_modal(),
            KeyCode::Char('y') => {
                let Some(Modal::CalendarDeleteConfirm(confirmation)) = self.modal() else {
                    return None;
                };
                let calendar_id = confirmation.calendar_id.clone();
                self.mutation_state = MutationState::Deleting;
                return Some(
                    WorkerCommand::DeleteCalendar(DeleteCalendarRequest { calendar_id }).into(),
                );
            }
            _ => {}
        }
        None
    }
}
