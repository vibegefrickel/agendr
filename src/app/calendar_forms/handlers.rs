//! The keys of the calendar list and of the create and the delete forms.

use super::{CalendarDeleteConfirmation, CalendarForm, CalendarManagerFocus};
use crate::{
    app::{App, AppCommand, Modal, Mode, history::MutationState, worker::WorkerCommand},
    model::DeleteCalendarRequest,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tuilibr::frame::Choice;

impl App {
    /// Selects the next calendar and stops at the last one.
    fn select_next_calendar(&mut self) {
        if !self.snapshot.calendars.is_empty() {
            self.selected_calendar =
                (self.selected_calendar + 1).min(self.snapshot.calendars.len() - 1);
        }
    }

    /// Opens the Calendar Manager in place of every other overlay, with the focus in the list.
    pub(crate) fn open_calendar_manager(&mut self) {
        self.pending_go = false;
        self.selected_calendar = self
            .selected_calendar
            .min(self.snapshot.calendars.len().saturating_sub(1));
        self.reset_modals_to(Modal::CalendarManager(CalendarManagerFocus::List));
    }

    /// Handles the calendar list: the selection, the visibility and the keys that open the
    /// details pane and the forms.
    pub(in crate::app) fn handle_calendar_manager(&mut self, key: KeyEvent) -> Option<AppCommand> {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_all_modals(),
            KeyCode::Char('j') | KeyCode::Down => self.select_next_calendar(),
            KeyCode::Char('k') | KeyCode::Up => {
                self.selected_calendar = self.selected_calendar.saturating_sub(1);
            }
            KeyCode::Char(' ') | KeyCode::Enter => return self.toggle_selected_calendar(),
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Char('l' | 'i') => {
                self.focus_calendar_details();
            }
            KeyCode::Char('a') if self.calendar_capabilities.can_create => {
                self.open_calendar_create();
            }
            KeyCode::Char('x') => self.open_calendar_delete_confirm(),
            KeyCode::Char('?') => self.enter_modal(Modal::Help { scroll: 0 }),
            _ => {}
        }
        None
    }

    /// Shows or hides the selected calendar in the views. The worker saves the choice in the
    /// cache.
    pub(in crate::app) fn toggle_selected_calendar(&mut self) -> Option<AppCommand> {
        let calendar = self.snapshot.calendars.get_mut(self.selected_calendar)?;
        calendar.enabled = !calendar.enabled;
        self.pending_calendar_toggles
            .insert(calendar.id.clone(), calendar.enabled);
        Some(WorkerCommand::SetCalendarEnabled(calendar.id.clone(), calendar.enabled).into())
    }

    /// Selects the calendar of a click in the list. It tells whether the click was on the
    /// selected calendar, which shows or hides it. While the details pane has the focus, the
    /// click leaves the pane first, and a change asks the unsaved-changes question.
    pub(in crate::app) fn click_calendar(&mut self, index: usize) -> bool {
        if self.mode() == Mode::CalendarDetails {
            self.leave_calendar_details();
            if self.mode() == Mode::CalendarManager {
                self.selected_calendar = index;
            }
            return false;
        }
        let toggles = index == self.selected_calendar;
        self.selected_calendar = index;
        toggles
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
            KeyCode::Left if form.is_choice() => form.adjust(-1, &self.calendar_sources),
            KeyCode::Right | KeyCode::Char(' ') if form.is_choice() => {
                form.adjust(1, &self.calendar_sources);
            }
            _ => {
                self.handle_text_key(&key);
            }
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
        match self.question_choice(&key, &['n', 'q'])? {
            Choice::Cancel => self.cancel_calendar_modal(),
            Choice::Picked(_) => {
                let Some(Modal::CalendarDeleteConfirm(confirmation)) = self.modal() else {
                    return None;
                };
                let calendar_id = confirmation.calendar_id.clone();
                self.mutation_state = MutationState::Deleting;
                return Some(
                    WorkerCommand::DeleteCalendar(DeleteCalendarRequest { calendar_id }).into(),
                );
            }
        }
        None
    }
}
