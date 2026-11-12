//! The key dispatch per mode and the key handlers of the normal mode.

use crate::app::{
    App, AppCommand, Modal, Mode, QueryList, Zoom, action::UserAction, worker::WorkerCommand,
};
use chrono::NaiveDate;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// The first key of a two-key command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyPrefix {
    /// `g` waits for the key of today or the Calendar Manager.
    G,
}

/// A move of the active date that takes a signed step.
type DateMove = fn(&mut App, i32);

impl App {
    /// Dispatches one key on the date of the app clock.
    pub fn handle_key(&mut self, key: KeyEvent) -> Option<AppCommand> {
        self.handle_key_at(key, self.clock.today())
    }

    /// Dispatches one key with `today` as the current date, so that a test fixes the date.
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

    /// Runs the key after a `g` prefix: today or the Calendar Manager.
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

    /// Dispatches a key of the normal mode: navigation, selection, event actions and overlays.
    fn handle_normal(&mut self, key: KeyEvent, today: NaiveDate) -> Option<AppCommand> {
        if self.pending_prefix == Some(KeyPrefix::G) {
            return self.handle_pending_g(key, today);
        }
        if let Some((navigate, direction)) = self.date_move(key) {
            return Some(self.navigate_and_load(navigate, direction));
        }
        if self.select_with_key(key) {
            return None;
        }
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let step = i64::from(self.config.event.move_step_minutes);
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('+' | '=') => return self.execute_action(UserAction::ZoomOut),
            KeyCode::Char('-') => return self.execute_action(UserAction::ZoomIn),
            KeyCode::PageUp if self.zoom.has_time_grid() => self.scroll_timeline(-120),
            KeyCode::PageDown if self.zoom.has_time_grid() => self.scroll_timeline(120),
            KeyCode::Char('g') => self.pending_prefix = Some(KeyPrefix::G),
            KeyCode::Char('t') => return self.execute_action_at(UserAction::Today, today),
            KeyCode::Char('c') => self.toggle_sidebar(),
            KeyCode::Char('[') => self.step_sidebar_calendar(false),
            KeyCode::Char(']') => self.step_sidebar_calendar(true),
            KeyCode::Char('/') => return self.execute_action(UserAction::Search),
            KeyCode::Char(':') => self.enter_modal(Modal::Palette(QueryList::default())),
            KeyCode::Char('n') => return self.execute_action(UserAction::CreateEvent),
            KeyCode::Char('a' | 'i') => return self.execute_action(UserAction::InsertEvent),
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
            KeyCode::Enter => return self.handle_normal_enter(),
            _ => {}
        }
        None
    }

    /// Moves the selection on Tab or on a row key. It tells whether the key was such a key.
    fn select_with_key(&mut self, key: KeyEvent) -> bool {
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let day_columns = matches!(self.zoom, Zoom::Days(_));
        match key.code {
            KeyCode::Tab if self.zoom.shows_events() => {
                self.move_active_date_event_selection(1, true);
            }
            KeyCode::BackTab if self.zoom.shows_events() => {
                self.move_active_date_event_selection(-1, true);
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
            _ => return false,
        }
        true
    }

    /// Gives the date move of a key in the normal mode. The Year moves the active date to the
    /// neighbor cell on the screen. The Fortnight and the Month move it by a week on the row
    /// keys. The Years level moves it by a year or a decade. The other levels use the row keys
    /// to select an event.
    fn date_move(&self, key: KeyEvent) -> Option<(DateMove, i32)> {
        if self.zoom == Zoom::Years {
            return Self::years_move(key);
        }
        let alt = key.modifiers.contains(KeyModifiers::ALT);
        let year = self.zoom == Zoom::Year;
        let day_rows = self.zoom_has_day_cells();
        match key.code {
            KeyCode::Char('j') | KeyCode::Down if !alt && year => {
                Some((Self::navigate_year_row, 1))
            }
            KeyCode::Char('k') | KeyCode::Up if !alt && year => Some((Self::navigate_year_row, -1)),
            KeyCode::Char('h') | KeyCode::Left if !alt && year => {
                Some((Self::navigate_year_column, -1))
            }
            KeyCode::Char('l') | KeyCode::Right if !alt && year => {
                Some((Self::navigate_year_column, 1))
            }
            KeyCode::Char('j') | KeyCode::Down if !alt && day_rows => {
                Some((Self::navigate_date, 7))
            }
            KeyCode::Char('k') | KeyCode::Up if !alt && day_rows => Some((Self::navigate_date, -7)),
            KeyCode::Char('h') if !alt => Some((Self::navigate_date, -1)),
            KeyCode::Char('l') if !alt => Some((Self::navigate_date, 1)),
            KeyCode::Left => Some((Self::navigate_date, -1)),
            KeyCode::Right => Some((Self::navigate_date, 1)),
            KeyCode::Char('H') => Some((Self::navigate_period, -1)),
            KeyCode::Char('L') => Some((Self::navigate_period, 1)),
            _ => None,
        }
    }

    /// Gives the move of a key on the Years screen: one year along a row, one decade across the
    /// rows. `H` and `L` move by a decade, as they move by the period of the other levels.
    fn years_move(key: KeyEvent) -> Option<(DateMove, i32)> {
        if key.modifiers.contains(KeyModifiers::ALT) {
            return None;
        }
        let delta = match key.code {
            KeyCode::Char('h') | KeyCode::Left => -1,
            KeyCode::Char('l') | KeyCode::Right => 1,
            KeyCode::Char('k' | 'H') | KeyCode::Up => -10,
            KeyCode::Char('j' | 'L') | KeyCode::Down => 10,
            _ => return None,
        };
        Some((Self::navigate_years, delta))
    }

    /// Opens the Year of the selected year, the week of the selected day, or the Details of the
    /// selected event.
    fn handle_normal_enter(&mut self) -> Option<AppCommand> {
        if self.zoom == Zoom::Years {
            self.open_year(self.active_date);
            return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
        }
        // The Fortnight, the Month and the Year are overviews. Enter opens the seven days of the
        // selected day.
        if matches!(self.zoom, Zoom::Fortnight | Zoom::Month | Zoom::Year) {
            self.set_zoom(Zoom::Days(7));
            return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
        }
        if let Some(event) = self.selected_event_ref().cloned() {
            self.interaction_context = Some(self.interaction_context_for(&event));
            self.enter_modal(Modal::Details { scroll: 0 });
        }
        None
    }

    /// Runs one date move and asks the worker for the events of the new range.
    fn navigate_and_load(&mut self, navigate: DateMove, direction: i32) -> AppCommand {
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
}

mod overlays;

#[cfg(test)]
mod tests;
