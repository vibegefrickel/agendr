//! The keys of the event editor, its save and the paths that open it.

use super::{EventForm, FormField, RecurrenceMutationAction};
use crate::{
    app::{
        App, AppCommand, Modal, alarm_editor::AlarmEditorState, history::MutationState,
        worker::EventMutation,
    },
    model::Event,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    /// Handles a key in the open event editor. Ctrl-S saves from every field.
    pub(in crate::app) fn handle_form(&mut self, key: KeyEvent) -> Option<AppCommand> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            return self.save_form();
        }
        let Some(Modal::Form(form)) = self.modal_stack.last_mut() else {
            return None;
        };
        let alarms_locked = form.field() == FormField::Alarms
            && form.all_day
            && !form.alarm_state.allows_all_day_actions();
        // The navigation keys and Esc must leave a locked field.
        let navigates = matches!(
            key.code,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down | KeyCode::Esc
        );
        if alarms_locked && !navigates {
            self.set_error("Reminders are unavailable for all-day events");
            return None;
        }
        if form.field() == FormField::Alarms
            && !alarms_locked
            && let Some(result) = form.alarm_state.handle_key(key, &form.time_zone)
        {
            match result {
                Ok(changed) => form.dirty |= changed,
                Err(error) => self.set_error(error),
            }
            return None;
        }
        match key.code {
            KeyCode::Esc => {
                if form.dirty {
                    self.enter_modal(Modal::DiscardConfirm);
                } else {
                    self.finish_editor_cancel();
                }
            }
            KeyCode::Tab | KeyCode::Down => form.next_field(),
            KeyCode::BackTab | KeyCode::Up => form.previous_field(),
            KeyCode::Left => {
                let changes_value = form.is_toggle();
                form.adjust(-1, &self.snapshot.calendars, self.clock);
                form.dirty |= changes_value;
            }
            KeyCode::Right => {
                let changes_value = form.is_toggle();
                form.adjust(1, &self.snapshot.calendars, self.clock);
                form.dirty |= changes_value;
            }
            KeyCode::Char(' ') if form.field() == FormField::Weekdays => {
                form.toggle_weekday();
                form.dirty = true;
            }
            KeyCode::Char(' ') if form.is_toggle() => {
                form.adjust(1, &self.snapshot.calendars, self.clock);
                form.dirty = true;
            }
            KeyCode::Backspace => {
                form.dirty |= form.backspace(self.clock);
            }
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                form.dirty |= form.push(character, self.clock);
            }
            _ => {}
        }
        None
    }

    /// Turns the form into a create or an update. A second Ctrl-S during a save does nothing.
    fn save_form(&mut self) -> Option<AppCommand> {
        if self.mutation_state == MutationState::Saving {
            return None;
        }
        let form = self.event_form()?;
        let (draft, span, alarm_mutation) =
            match form.to_draft(&self.snapshot.calendars, self.clock) {
                Ok(parts) => parts,
                Err(error) => {
                    self.set_error(error);
                    return None;
                }
            };
        let time_mutation = match form.time_mutation() {
            Ok(mutation) => mutation,
            Err(error) => {
                self.set_error(error);
                return None;
            }
        };
        let recurrence_scope = form.recurrence_scope;
        self.mutation_state = MutationState::Saving;
        let mutation = if draft.id.is_some() {
            EventMutation::Update {
                event: draft,
                span,
                recurrence_scope,
                alarms: alarm_mutation,
                time_mutation,
            }
        } else {
            EventMutation::Create { event: draft }
        };
        Some(mutation.into())
    }

    /// Answers the discard question: `y` saves, `n` discards, Esc goes back to the form.
    pub(in crate::app) fn handle_discard_confirm(&mut self, key: KeyEvent) -> Option<AppCommand> {
        match key.code {
            KeyCode::Char('y' | 'Y') => {
                self.leave_modal();
                return self.handle_form(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
            }
            KeyCode::Char('n' | 'N') => {
                self.leave_modal();
                self.finish_editor_cancel();
            }
            KeyCode::Esc => self.leave_modal(),
            _ => {}
        }
        None
    }

    /// Opens a new event editor with a clean state, so that every editor origin starts the same.
    pub(super) fn open_event_form(&mut self, form: EventForm) {
        self.mutation_state = MutationState::Idle;
        self.enter_modal(Modal::Form(Box::new(form)));
    }

    /// Opens a create form in the default calendar.
    pub(in crate::app) fn begin_new_form(&mut self) {
        let writable = self.default_calendar().and_then(|default| {
            self.snapshot
                .calendars
                .iter()
                .position(|calendar| calendar.id == default.id)
        });
        match writable {
            Some(index) => {
                let form = EventForm::new(
                    index,
                    &self.snapshot.calendars,
                    self.active_date,
                    self.suggested_start_minute(),
                    self.config.event.default_duration_minutes,
                    self.clock,
                );
                self.open_event_form(form);
            }
            None => {
                self.set_error("No writable calendars are available");
            }
        }
    }

    /// Opens the editor for `event`. A recurring event asks for the scope first.
    pub(in crate::app) fn begin_edit_event(&mut self, event: Event) {
        if !self.require_writable_calendar(&event) {
            return;
        }
        if event.has_recurrence {
            self.ensure_interaction_context(&event);
            self.ask_recurring_scope(event.id, RecurrenceMutationAction::Edit);
            return;
        }
        self.ensure_interaction_context(&event);
        let form = EventForm::from_event(&event, &self.snapshot.calendars, self.clock);
        self.open_event_form(form);
    }

    /// Opens a create form with the values of `event`. Protected alarms block the copy.
    pub(in crate::app) fn begin_duplicate_event(&mut self, event: &Event) {
        if !self.require_writable_calendar(event) {
            return;
        }
        if AlarmEditorState::from_existing(&event.alarms).is_protected() {
            self.set_error("This event has custom/protected alarms and cannot be duplicated");
            return;
        }
        self.ensure_interaction_context(event);
        let form = EventForm::duplicate_from(event, &self.snapshot.calendars, self.clock);
        self.open_event_form(form);
    }

    /// If the calendar of `event` takes no changes, gives false and shows an error.
    pub(super) fn require_writable_calendar(&mut self, event: &Event) -> bool {
        let writable = self
            .calendar(&event.calendar_id)
            .is_some_and(|calendar| calendar.is_writable);
        if !writable {
            self.set_error("This calendar is read-only");
        }
        writable
    }
}
