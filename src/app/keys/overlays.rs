//! The key handlers of the simple overlays: the Help, the Details, the search, the palette and
//! the date jump.

use crate::app::{
    App, AppCommand, Modal, QueryList, Zoom, action::UserAction, search::parse_date_jump_on,
    worker::WorkerCommand,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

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

    /// Scrolls the Details or Help popup by a line or a page. Other keys change nothing.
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

    /// Runs an event action from the Details, opens its link, or scrolls the Details.
    pub(super) fn handle_details(&mut self, key: KeyEvent) -> Option<AppCommand> {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_details(),
            KeyCode::Char('e') => return self.details_event_action(UserAction::EditEvent),
            KeyCode::Char('D') => return self.details_event_action(UserAction::DuplicateEvent),
            KeyCode::Char('d') => return self.details_event_action(UserAction::DeleteEvent),
            KeyCode::Char('o') => return self.open_detail_link(),
            code => self.scroll_popup_with_key(code),
        }
        None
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
            KeyCode::Enter => {
                let open_details = key.modifiers.contains(KeyModifiers::SHIFT);
                return self.open_search_result(selected, open_details);
            }
            KeyCode::Down | KeyCode::Tab => {
                self.edit_query_list(|search| search.select_next(count));
            }
            KeyCode::Up | KeyCode::BackTab => self.edit_query_list(QueryList::select_previous),
            KeyCode::Backspace => {
                self.edit_query_list(QueryList::pop);
                self.refresh_search_results();
            }
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.edit_query_list(|search| search.push(character));
                self.refresh_search_results();
            }
            _ => {}
        }
        None
    }

    /// Shows the search result at `selected` in the Agenda. With `open_details`, its Details
    /// open on top. Without a result, nothing changes.
    fn open_search_result(&mut self, selected: usize, open_details: bool) -> Option<AppCommand> {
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
        if open_details {
            // The rank reads the active date, so the list under Details changes with it.
            let selected_ids = self.selected_search_event_ids();
            self.refresh_search_results_keeping(selected_ids);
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

    /// Edits the date of the date jump, or goes to the date on Enter.
    pub(super) fn handle_date_jump(&mut self, key: KeyEvent) -> Option<AppCommand> {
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

    /// Opens the URL of the Details event. Without a URL, Apple Maps shows the location.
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
