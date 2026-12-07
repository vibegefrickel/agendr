//! The keys of the event editor, its save and the paths that open it.

use super::{CHANGE_PENDING, EventForm, FormAccess, FormField, RecurrenceMutationAction};
use crate::app::question::folded_case;
use crate::{
    app::{
        App, AppCommand, Modal,
        alarm_editor::AlarmEditorState,
        history::MutationState,
        worker::{EventMutation, WorkerCommand},
    },
    model::Event,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tuilibr::frame::Choice;

impl App {
    /// Handles a key in the open event editor. Ctrl-S saves from every field.
    pub(in crate::app) fn handle_form(&mut self, key: KeyEvent) -> Option<AppCommand> {
        if self.event_form().is_some_and(EventForm::is_read_only) {
            return self.handle_read_only_form(key);
        }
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
        // Every preset of `a` is relative, and an all-day form takes only absolute alarms.
        if form.field() == FormField::Alarms
            && form.all_day
            && key.code == KeyCode::Char('a')
            && form.alarm_state.is_browsing()
        {
            self.set_error("Reminders are unavailable for all-day events");
            return None;
        }
        if form.field() == FormField::Alarms
            && !alarms_locked
            && let Some(result) = form.alarm_state.handle_key(key, form.time_zone.text())
        {
            match result {
                Ok(changed) => form.dirty |= changed,
                Err(error) => self.set_error(error),
            }
            return None;
        }
        // In a text field, the arrow keys move the cursor. In the other rows, they change the
        // value or move the weekday cursor.
        let text_focus = form.focused_text_field_mut().is_some();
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
            KeyCode::Left | KeyCode::Right if !text_focus => {
                let direction = if key.code == KeyCode::Left { -1 } else { 1 };
                let changes_value = form.is_toggle();
                form.adjust(direction, &self.snapshot.calendars, &self.clock);
                form.dirty |= changes_value;
            }
            KeyCode::Char(' ') if form.field() == FormField::Weekdays => {
                form.toggle_weekday();
                form.dirty = true;
            }
            KeyCode::Char(' ') if form.is_toggle() => {
                form.adjust(1, &self.snapshot.calendars, &self.clock);
                form.dirty = true;
            }
            KeyCode::Char('o') if !text_focus => return self.open_form_link(),
            _ => {
                self.handle_text_key(&key);
            }
        }
        None
    }

    /// Scrolls the rows of a read-only form. No key changes a value, and Esc never asks.
    fn handle_read_only_form(&mut self, key: KeyEvent) -> Option<AppCommand> {
        match key.code {
            KeyCode::Tab | KeyCode::Down | KeyCode::Char('j') => {
                self.scroll_modal(|scroll| scroll.saturating_add(1));
            }
            KeyCode::BackTab | KeyCode::Up | KeyCode::Char('k') => {
                self.scroll_modal(|scroll| scroll.saturating_sub(1));
            }
            KeyCode::PageDown => self.scroll_modal(|scroll| scroll.saturating_add(8)),
            KeyCode::PageUp => self.scroll_modal(|scroll| scroll.saturating_sub(8)),
            KeyCode::Char('o') => return self.open_form_link(),
            KeyCode::Char('?') => self.enter_modal(Modal::Help { scroll: 0 }),
            KeyCode::Esc => self.finish_editor_cancel(),
            _ => {}
        }
        None
    }

    /// Opens the URL of the form in macOS. Without a URL, Apple Maps shows the location.
    fn open_form_link(&mut self) -> Option<AppCommand> {
        let Some(target) = self.event_form().and_then(link_target) else {
            self.set_error("This event has no URL or location to open");
            return None;
        };
        Some(WorkerCommand::OpenUrl(target).into())
    }

    /// Turns the form into a create or an update. A second Ctrl-S during a save does nothing.
    fn save_form(&mut self) -> Option<AppCommand> {
        if self.mutation_state == MutationState::Saving {
            return None;
        }
        let form = self.event_form().filter(|form| !form.is_read_only())?;
        let (draft, span, alarm_mutation) =
            match form.to_draft(&self.snapshot.calendars, &self.clock) {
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
        // Both cases of `y` and `n` answer.
        match self.question_choice(&folded_case(key), &[])? {
            // The details pane of the Calendar Manager asks the same question.
            Choice::Picked(index) if self.calendar_details().is_some() => {
                self.leave_modal();
                return self.answer_calendar_details_question(index == 0);
            }
            Choice::Picked(0) => {
                self.leave_modal();
                return self.handle_form(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
            }
            Choice::Picked(_) => {
                self.leave_modal();
                self.finish_editor_cancel();
            }
            Choice::Cancel => self.leave_modal(),
        }
        None
    }

    /// Opens a new event editor with a clean state, so that every editor origin starts the same.
    pub(in crate::app) fn open_event_form(&mut self, form: EventForm) {
        self.mutation_state = MutationState::Idle;
        // The limit of the last read-only form does not fit the new form.
        self.form_scroll_limit = None;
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
                    &self.clock,
                );
                self.open_event_form(form);
            }
            None => {
                self.set_error("No writable calendars are available");
            }
        }
    }

    /// Opens the editor for `event`. A recurring event asks for the scope first. The event of
    /// a read-only calendar opens a read-only editor without the question.
    pub(in crate::app) fn begin_edit_event(&mut self, event: Event) {
        if self.event_change_is_pending() {
            self.set_notice(CHANGE_PENDING);
            return;
        }
        let Some(calendar) = self.calendar(&event.calendar_id) else {
            self.set_error("This calendar is read-only");
            return;
        };
        let read_only =
            (!calendar.is_writable).then(|| format!("Calendar “{}” is read-only", calendar.title));
        self.ensure_interaction_context(&event);
        if let Some(notice) = read_only {
            let mut form = EventForm::from_event(&event, &self.snapshot.calendars, &self.clock);
            form.access = FormAccess::ReadOnly { scroll: 0 };
            self.open_event_form(form);
            self.set_notice(notice);
            return;
        }
        if event.has_recurrence {
            self.ask_recurring_scope(event.id, RecurrenceMutationAction::Edit);
            return;
        }
        let form = EventForm::from_event(&event, &self.snapshot.calendars, &self.clock);
        self.open_event_form(form);
    }

    /// Opens a create form with the values of `event`. Protected alarms block the copy.
    pub(in crate::app) fn begin_duplicate_event(&mut self, event: &Event) {
        if self.event_change_is_pending() {
            self.set_notice(CHANGE_PENDING);
            return;
        }
        if !self.require_writable_calendar(event) {
            return;
        }
        // The copy reads the alarms like the form, so an alarm that the form protects stops it.
        if AlarmEditorState::from_event_alarms(
            &event.alarms,
            event.all_day,
            event.time_zone_provenance,
        )
        .is_protected()
        {
            self.set_error("This event has custom/protected alarms and cannot be duplicated");
            return;
        }
        self.ensure_interaction_context(event);
        let form = EventForm::duplicate_from(event, &self.snapshot.calendars, &self.clock);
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

/// Gives the target of `o`: the URL, else an Apple Maps search for the location.
fn link_target(form: &EventForm) -> Option<String> {
    let url = form.url.text().trim();
    let location = form.location.text().trim();
    if !url.is_empty() {
        Some(url.to_owned())
    } else if !location.is_empty() {
        Some(format!(
            "https://maps.apple.com/?q={}",
            encode_url_component(location)
        ))
    } else {
        None
    }
}

/// Percent-encodes every byte outside the unreserved set of RFC 3986, so that a location
/// fits into a query string.
pub(super) fn encode_url_component(value: &str) -> String {
    value
        .bytes()
        .map(|byte| match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                char::from(byte).to_string()
            }
            _ => format!("%{byte:02X}"),
        })
        .collect()
}
