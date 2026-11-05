//! The key handlers of the normal mode and of the simple modals.

use crate::app::{
    App, AppCommand, Modal, Mode, QueryList, Zoom, action::UserAction, search::parse_date_jump_on,
    worker::WorkerCommand,
};
use chrono::NaiveDate;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// The first key of a two-key command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyPrefix {
    /// `g` waits for the key of today or the Calendar Manager.
    G,
}

impl App {
    /// Handles one key on the date of the app clock.
    pub fn handle_key(&mut self, key: KeyEvent) -> Option<AppCommand> {
        self.handle_key_at(key, self.clock.today())
    }

    /// Handles one key with `today` as the current date, so that a test fixes the date.
    pub(super) fn handle_key_at(&mut self, key: KeyEvent, today: NaiveDate) -> Option<AppCommand> {
        if key.kind == crossterm::event::KeyEventKind::Release {
            return None;
        }
        if key.code == KeyCode::Esc && self.drag_session.event_id.is_some() {
            self.cancel_drag_session();
            return None;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return None;
        }
        match self.mode() {
            Mode::Normal => self.handle_normal(key, today),
            Mode::Calendars => self.handle_calendars(key),
            Mode::CalendarManager => self.handle_calendar_manager(key),
            Mode::CalendarManagerDetails => self.handle_calendar_manager_details(key),
            Mode::CalendarCreate => self.handle_calendar_create(key),
            Mode::CalendarRename | Mode::CalendarColor => self.handle_calendar_edit(key),
            Mode::CalendarDeleteConfirm => self.handle_calendar_delete_confirm(key),
            Mode::QuickAdd => self.handle_quick_add(key),
            Mode::InsertLine => self.handle_insert_line(key),
            Mode::Details => self.handle_details(key),
            Mode::Search => self.handle_search(key),
            Mode::Palette => self.handle_palette(key),
            Mode::DateJump => self.handle_date_jump(key),
            Mode::Form => self.handle_form(key),
            Mode::DiscardConfirm => self.handle_discard_confirm(key),
            Mode::Delete => self.handle_delete(key),
            Mode::RecurringEditScope | Mode::RecurringDeleteScope => {
                self.handle_recurring_scope(key)
            }
            Mode::Help => {
                self.handle_help(key);
                None
            }
        }
    }

    /// Closes or scrolls the Help overlay. No other key reaches the normal mode from it.
    fn handle_help(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | '?') => self.leave_modal(),
            KeyCode::Char('j') | KeyCode::Down => {
                self.scroll_modal(|scroll| scroll.saturating_add(1));
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.scroll_modal(|scroll| scroll.saturating_sub(1));
            }
            KeyCode::PageDown => self.scroll_modal(|scroll| scroll.saturating_add(8)),
            KeyCode::PageUp => self.scroll_modal(|scroll| scroll.saturating_sub(8)),
            KeyCode::Home => self.scroll_modal(|_| 0),
            KeyCode::End => self.scroll_modal(|_| u16::MAX),
            _ => {}
        }
    }

    /// Shows or hides the calendar sidebar. A shown sidebar gets the key focus.
    pub(super) fn toggle_sidebar(&mut self) {
        self.close_all_modals();
        self.sidebar_visible = !self.sidebar_visible;
        if self.sidebar_visible {
            self.enter_modal(Modal::Calendars);
        }
    }

    /// Shows the calendar sidebar with the key focus.
    fn focus_sidebar(&mut self) {
        self.sidebar_visible = true;
        self.reset_modals_to(Modal::Calendars);
    }

    /// Handles the key after a `g` prefix: today or the Calendar Manager.
    fn handle_pending_g(&mut self, key: KeyEvent, today: NaiveDate) -> Option<AppCommand> {
        self.pending_prefix = None;
        match key.code {
            KeyCode::Char('g') => {
                return self.execute_action_at(UserAction::Today, today);
            }
            KeyCode::Char('c') => {
                self.open_calendar_manager();
                return None;
            }
            _ => {}
        }
        Some(WorkerCommand::EnsureRange(self.visible_range_request()).into())
    }

    /// Handles a key of the normal mode: navigation, selection, event actions and overlays.
    fn handle_normal(&mut self, key: KeyEvent, today: NaiveDate) -> Option<AppCommand> {
        if self.pending_prefix == Some(KeyPrefix::G) {
            return self.handle_pending_g(key, today);
        }
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        // The grid levels move the active date by a week. The other levels select an event.
        let day_rows = self.zoom_has_day_cells();
        let day_columns = matches!(self.zoom, Zoom::Days(_));
        let step = i64::from(self.config.event.move_step_minutes);
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Tab if self.zoom != Zoom::Year => {
                self.move_active_date_event_selection(1, true);
            }
            KeyCode::BackTab if self.zoom != Zoom::Year => {
                self.move_active_date_event_selection(-1, true);
            }
            KeyCode::Char('j') | KeyCode::Down if !alt && day_rows => {
                return Some(self.navigate_and_load(Self::navigate_date, 7));
            }
            KeyCode::Char('k') | KeyCode::Up if !alt && day_rows => {
                return Some(self.navigate_and_load(Self::navigate_date, -7));
            }
            // The day levels move among the events of the active date and keep the date.
            KeyCode::Char('j') | KeyCode::Down if !alt && day_columns => {
                self.move_active_date_event_selection(1, false);
            }
            KeyCode::Char('k') | KeyCode::Up if !alt && day_columns => {
                self.move_active_date_event_selection(-1, false);
            }
            KeyCode::Char('j') if !alt => self.move_selection(1),
            KeyCode::Char('k') if !alt => self.move_selection(-1),
            KeyCode::Down => self.move_selection(1),
            KeyCode::Up => self.move_selection(-1),
            KeyCode::Char('+' | '=') => return self.execute_action(UserAction::ZoomOut),
            KeyCode::Char('-') => return self.execute_action(UserAction::ZoomIn),
            KeyCode::Char('h') if !alt => {
                return Some(self.navigate_and_load(Self::navigate_date, -1));
            }
            KeyCode::Char('l') if !alt => {
                return Some(self.navigate_and_load(Self::navigate_date, 1));
            }
            KeyCode::Left => return Some(self.navigate_and_load(Self::navigate_date, -1)),
            KeyCode::Right => return Some(self.navigate_and_load(Self::navigate_date, 1)),
            KeyCode::Char('H') => return Some(self.navigate_and_load(Self::navigate_period, -1)),
            KeyCode::Char('L') => return Some(self.navigate_and_load(Self::navigate_period, 1)),
            KeyCode::PageUp if matches!(self.zoom, Zoom::Days(_)) => self.scroll_timeline(-120),
            KeyCode::PageDown if matches!(self.zoom, Zoom::Days(_)) => self.scroll_timeline(120),
            KeyCode::Char('g') => self.pending_prefix = Some(KeyPrefix::G),
            KeyCode::Char('t') => return self.execute_action_at(UserAction::Today, today),
            KeyCode::Char('c') => self.toggle_sidebar(),
            KeyCode::Char('[') => self.step_sidebar_calendar(false),
            KeyCode::Char(']') => self.step_sidebar_calendar(true),
            KeyCode::Char('/') => return self.execute_action(UserAction::Search),
            KeyCode::Char(':') => self.enter_modal(Modal::Palette(QueryList::default())),
            KeyCode::Char('n') => return self.execute_action(UserAction::CreateEvent),
            KeyCode::Char('a') => return self.execute_action(UserAction::QuickAdd),
            KeyCode::Char('i') => return self.execute_action(UserAction::InsertEvent),
            KeyCode::Char('D') => {
                return self.selected_event_action(UserAction::DuplicateEvent);
            }
            KeyCode::Char('e') => return self.selected_event_action(UserAction::EditEvent),
            KeyCode::Char('d') => return self.selected_event_action(UserAction::DeleteEvent),
            KeyCode::Char('u') => return self.execute_action(UserAction::Undo),
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                return self.execute_action(UserAction::Redo);
            }
            KeyCode::Char('h') if alt => return self.move_selected_event(-1, 0),
            KeyCode::Char('l') if alt => return self.move_selected_event(1, 0),
            KeyCode::Char('j') if alt => return self.move_selected_event(0, step),
            KeyCode::Char('k') if alt => return self.move_selected_event(0, -step),
            KeyCode::Char('J') => return self.resize_selected_event(step),
            KeyCode::Char('K') => return self.resize_selected_event(-step),
            KeyCode::Char('r') => return self.execute_action(UserAction::Refresh),
            KeyCode::Char('R') => return self.execute_action(UserAction::RetryVisibleRange),
            KeyCode::Char('?') => self.enter_modal(Modal::Help { scroll: 0 }),
            KeyCode::Enter if self.zoom == Zoom::Year => {
                self.set_zoom(Zoom::Days(7));
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            KeyCode::Enter if self.selected_event_ref().is_some() => {
                if let Some(event) = self.selected_event_ref().cloned() {
                    self.interaction_context = Some(self.interaction_context_for(&event));
                }
                self.enter_modal(Modal::Details { scroll: 0 });
            }
            _ => {}
        }
        None
    }

    /// Runs one date move and asks the worker for the events of the new range.
    fn navigate_and_load(&mut self, navigate: fn(&mut Self, i32), direction: i32) -> AppCommand {
        navigate(self, direction);
        WorkerCommand::EnsureRange(self.visible_range_request()).into()
    }

    /// Focuses the sidebar and selects the previous or the next calendar.
    fn step_sidebar_calendar(&mut self, forward: bool) {
        if self.snapshot.calendars.is_empty() {
            return;
        }
        self.focus_sidebar();
        self.selected_calendar = if forward {
            (self.selected_calendar + 1).min(self.snapshot.calendars.len() - 1)
        } else {
            self.selected_calendar.saturating_sub(1)
        };
    }

    fn handle_details(&mut self, key: KeyEvent) -> Option<AppCommand> {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_details(),
            KeyCode::Char('e') => return self.details_event_action(UserAction::EditEvent),
            KeyCode::Char('D') => return self.details_event_action(UserAction::DuplicateEvent),
            KeyCode::Char('d') => return self.details_event_action(UserAction::DeleteEvent),
            KeyCode::Down | KeyCode::Char('j') => {
                self.scroll_modal(|scroll| scroll.saturating_add(1));
            }
            KeyCode::Up | KeyCode::Char('k') => {
                self.scroll_modal(|scroll| scroll.saturating_sub(1));
            }
            KeyCode::PageDown => self.scroll_modal(|scroll| scroll.saturating_add(8)),
            KeyCode::PageUp => self.scroll_modal(|scroll| scroll.saturating_sub(8)),
            KeyCode::Char('o') => return self.open_detail_link(),
            _ => {}
        }
        None
    }

    /// Edits the search query, moves through the results, or opens the selected result.
    pub(super) fn handle_search(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let Some(Modal::Search(search)) = self.modal() else {
            return None;
        };
        let selected = search.selected;
        match key.code {
            KeyCode::Esc => self.leave_modal(),
            KeyCode::Enter => {
                let open_details = key.modifiers.contains(KeyModifiers::SHIFT);
                if let Some((date, id)) = self.search_results().get(selected).map(|event| {
                    (
                        event.display_start_date_in(&self.clock.zone()),
                        event.id.clone(),
                    )
                }) {
                    self.active_date = date;
                    self.zoom = Zoom::Agenda;
                    if !self.select_visible_event_id(&id) {
                        self.clear_event_selection();
                    }
                    if open_details {
                        if let Some(event) = self
                            .visible_events()
                            .into_iter()
                            .find(|event| event.id == id)
                            .cloned()
                        {
                            self.interaction_context = Some(self.interaction_context_for(&event));
                        }
                        self.enter_modal(Modal::Details { scroll: 0 });
                    } else {
                        self.leave_modal();
                    }
                    return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
                }
            }
            KeyCode::Down | KeyCode::Tab => {
                let count = self.search_results().len();
                self.edit_query_list(|search| search.select_next(count));
            }
            KeyCode::Up | KeyCode::BackTab => self.edit_query_list(QueryList::select_previous),
            KeyCode::Backspace => self.edit_query_list(QueryList::pop),
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.edit_query_list(|search| search.push(character));
            }
            _ => {}
        }
        None
    }

    /// Changes the query or the selection of the search or the palette on top of the stack.
    fn edit_query_list(&mut self, change: impl FnOnce(&mut QueryList)) {
        if let Some(Modal::Search(list) | Modal::Palette(list)) = self.modal_mut() {
            change(list);
        }
    }

    /// Edits the palette query, moves through the commands, or runs the selected command.
    pub(super) fn handle_palette(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let Some(Modal::Palette(palette)) = self.modal() else {
            return None;
        };
        let selected = palette.selected;
        let entries = self.palette_entries();
        match key.code {
            KeyCode::Esc => self.leave_modal(),
            KeyCode::Down | KeyCode::Tab => {
                self.edit_query_list(|palette| palette.select_next(entries.len()));
            }
            KeyCode::Up | KeyCode::BackTab => self.edit_query_list(QueryList::select_previous),
            KeyCode::Backspace => self.edit_query_list(QueryList::pop),
            KeyCode::Enter => {
                if let Some(entry) = entries.get(selected).copied() {
                    if entry.enabled {
                        return self.execute_palette(entry.command);
                    }
                    self.set_error(entry.unavailable_reason().to_owned());
                }
            }
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.edit_query_list(|palette| palette.push(character));
            }
            _ => {}
        }
        None
    }

    fn handle_date_jump(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let today = self.clock.today();
        let Some(Modal::DateJump(input)) = self.modal_mut() else {
            return None;
        };
        match key.code {
            KeyCode::Esc => self.leave_modal(),
            KeyCode::Enter => match parse_date_jump_on(input, today) {
                Some(date) => return self.execute_action(UserAction::GoToDate(date)),
                None => {
                    self.set_error("Use YYYY-MM-DD, DD.MM.YYYY, today, tomorrow, or yesterday");
                }
            },
            KeyCode::Backspace => {
                input.pop();
            }
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                input.push(character);
            }
            _ => {}
        }
        None
    }

    fn open_detail_link(&mut self) -> Option<AppCommand> {
        let event = self.details_event_ref()?;
        let target = if !event.url.trim().is_empty() {
            event.url.clone()
        } else if !event.location.trim().is_empty() {
            format!(
                "https://maps.apple.com/?q={}",
                encode_url_component(&event.location)
            )
        } else {
            self.set_error("This event has no URL or location to open");
            return None;
        };
        Some(WorkerCommand::OpenUrl(target).into())
    }
}

fn encode_url_component(value: &str) -> String {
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

#[cfg(test)]
mod tests;
