//! The key handlers of the simple overlays: the Help, the search, the palette and the date
//! jump.

use crate::app::{
    App, AppCommand, Modal, QueryList, Zoom, action::UserAction, search::parse_date_jump_on,
    worker::WorkerCommand,
};
use crossterm::event::{KeyCode, KeyEvent};

impl App {
    /// Closes or scrolls the Help overlay. No other key reaches the normal mode from it.
    pub(super) fn handle_help(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | '?') => self.leave_modal(),
            KeyCode::Home => self.scroll_modal(|_| 0),
            KeyCode::End => self.scroll_modal(|_| u16::MAX),
            code => self.scroll_popup_with_key(code),
        }
    }

    /// Scrolls the Help popup by a line or a page. Other keys change nothing.
    fn scroll_popup_with_key(&mut self, code: KeyCode) {
        match code {
            KeyCode::Char('j') | KeyCode::Down => {
                self.scroll_modal(|scroll| scroll.saturating_add(1));
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.scroll_modal(|scroll| scroll.saturating_sub(1));
            }
            KeyCode::PageDown => self.scroll_modal(|scroll| scroll.saturating_add(8)),
            KeyCode::PageUp => self.scroll_modal(|scroll| scroll.saturating_sub(8)),
            _ => {}
        }
    }

    /// Edits the search query, moves through the results, or opens the selected result.
    pub(in crate::app) fn handle_search(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let Some(Modal::Search(search)) = self.modal() else {
            return None;
        };
        let selected = search.selected;
        let count = search.result_indices.len();
        match key.code {
            KeyCode::Esc => self.leave_modal(),
            KeyCode::Enter => return self.open_search_result(selected),
            KeyCode::Down | KeyCode::Tab => {
                self.edit_query_list(|search| search.select_next(count));
            }
            KeyCode::Up | KeyCode::BackTab => self.edit_query_list(QueryList::select_previous),
            _ => {
                self.handle_text_key(&key);
            }
        }
        None
    }

    /// Shows the search result at `selected` in the Agenda and closes the search. Without a
    /// result, nothing changes.
    fn open_search_result(&mut self, selected: usize) -> Option<AppCommand> {
        let (date, id) = self.search_results().get(selected).map(|event| {
            (
                event.display_start_date_in(&self.clock.zone()),
                event.id.clone(),
            )
        })?;
        self.active_date = date;
        self.zoom = Zoom::Agenda;
        if !self.select_visible_event_id(&id) {
            self.clear_event_selection();
        }
        self.leave_modal();
        Some(WorkerCommand::EnsureRange(self.visible_range_request()).into())
    }

    /// Changes the query or the selection of the search or the palette on top of the stack.
    fn edit_query_list(&mut self, change: impl FnOnce(&mut QueryList)) {
        if let Some(Modal::Search(list) | Modal::Palette(list)) = self.modal_mut() {
            change(list);
        }
    }

    /// Edits the palette query, moves through the commands, or runs the selected command.
    pub(in crate::app) fn handle_palette(&mut self, key: KeyEvent) -> Option<AppCommand> {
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
            KeyCode::Enter => {
                if let Some(entry) = entries.get(selected).copied() {
                    if entry.enabled() {
                        return self.execute_palette(entry.command);
                    }
                    self.set_error(entry.unavailable_reason().to_owned());
                }
            }
            _ => {
                self.handle_text_key(&key);
            }
        }
        None
    }

    /// Edits the date of the date jump, or goes to the date on Enter.
    pub(super) fn handle_date_jump(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let today = self.clock.today();
        let Some(Modal::DateJump(input)) = self.modal_mut() else {
            return None;
        };
        match key.code {
            KeyCode::Esc => self.leave_modal(),
            KeyCode::Enter => match parse_date_jump_on(input.text(), today) {
                Some(date) => return self.execute_action(UserAction::GoToDate(date)),
                None => {
                    self.set_error("Use YYYY-MM-DD, DD.MM.YYYY, today, tomorrow, or yesterday");
                }
            },
            _ => {
                self.handle_text_key(&key);
            }
        }
        None
    }
}
