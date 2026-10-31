//! The key handlers of the normal mode and of the simple modals, and the action dispatcher.

use crate::{
    app::{
        AgendaAnchor, App, AppCommand, Modal, Mode, QueryList, View, drag::EventMoveTarget,
        search::parse_date_jump_on, worker::WorkerCommand,
    },
    model::Event,
};
use chrono::NaiveDate;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

/// Provider-neutral intent produced by keyboard controls, the command palette,
/// and (eventually) pointer-driven UI. The dispatcher below is the only UI
/// entry point that starts an event workflow.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UserAction {
    CreateEvent,
    QuickAdd,
    EditEvent(String),
    DuplicateEvent(String),
    DeleteEvent(String),
    MoveEvent {
        event_id: String,
        target: EventMoveTarget,
    },
    Search,
    OpenDateJump,
    GoToDate(NaiveDate),
    Today,
    ChangeView(View),
    Refresh,
    RetryVisibleRange,
    ToggleSidebar,
    /// Internal history actions intentionally have no key binding yet. They
    /// reuse the ordinary worker commands after a provider-confirmed record.
    Undo,
    Redo,
}

/// The first key of a two-key command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum KeyPrefix {
    /// `g` waits for the key of a view jump.
    G,
}

impl App {
    pub fn handle_key(&mut self, key: KeyEvent) -> Option<AppCommand> {
        self.handle_key_at(key, self.clock.today())
    }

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
    fn toggle_sidebar(&mut self) {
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

    /// Keeps `handle_normal` short; a `g` prefix turns the next key into a view jump.
    fn handle_pending_g(&mut self, key: KeyEvent, today: NaiveDate) -> Option<AppCommand> {
        self.pending_prefix = None;
        match key.code {
            KeyCode::Char('g') => {
                return self.execute_action_at(UserAction::Today, today);
            }
            KeyCode::Char('d') => {
                return self.execute_action(UserAction::ChangeView(View::Day));
            }
            KeyCode::Char('w') => {
                return self.execute_action(UserAction::ChangeView(View::Week));
            }
            KeyCode::Char('m') => {
                return self.execute_action(UserAction::ChangeView(View::Month));
            }
            KeyCode::Char('a') => {
                return self.execute_action(UserAction::ChangeView(View::Agenda));
            }
            KeyCode::Char('c') => {
                self.open_calendar_manager();
                return None;
            }
            _ => {}
        }
        Some(WorkerCommand::EnsureRange(self.visible_range_request()).into())
    }

    fn handle_normal(&mut self, key: KeyEvent, today: NaiveDate) -> Option<AppCommand> {
        if self.pending_prefix == Some(KeyPrefix::G) {
            return self.handle_pending_g(key, today);
        }
        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Tab if matches!(self.view, View::Month) => self.move_month_event_selection(1),
            KeyCode::BackTab if matches!(self.view, View::Month) => {
                self.move_month_event_selection(-1);
            }
            KeyCode::Char('j')
                if !key.modifiers.contains(KeyModifiers::ALT)
                    && matches!(self.view, View::Month | View::Week) =>
            {
                self.navigate_date(7);
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            KeyCode::Char('k')
                if !key.modifiers.contains(KeyModifiers::ALT)
                    && matches!(self.view, View::Month | View::Week) =>
            {
                self.navigate_date(-7);
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            KeyCode::Down if matches!(self.view, View::Month) => {
                self.navigate_date(7);
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            KeyCode::Up if matches!(self.view, View::Month) => {
                self.navigate_date(-7);
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            KeyCode::Char('j') if !key.modifiers.contains(KeyModifiers::ALT) => {
                self.move_selection(1);
            }
            KeyCode::Char('k') if !key.modifiers.contains(KeyModifiers::ALT) => {
                self.move_selection(-1);
            }
            KeyCode::Down => self.move_selection(1),
            KeyCode::Up => self.move_selection(-1),
            KeyCode::Char('h') if !key.modifiers.contains(KeyModifiers::ALT) => {
                self.navigate_date(-1);
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            KeyCode::Char('l') if !key.modifiers.contains(KeyModifiers::ALT) => {
                self.navigate_date(1);
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            KeyCode::Left => {
                self.navigate_date(-1);
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            KeyCode::Right => {
                self.navigate_date(1);
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            KeyCode::Char('H') => {
                self.navigate_period(-1);
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            KeyCode::Char('L') => {
                self.navigate_period(1);
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            KeyCode::PageUp => self.scroll_timeline(-120),
            KeyCode::PageDown => self.scroll_timeline(120),
            KeyCode::Char('g') => self.pending_prefix = Some(KeyPrefix::G),
            KeyCode::Char('t') => return self.execute_action_at(UserAction::Today, today),
            KeyCode::Char('c') => self.toggle_sidebar(),
            KeyCode::Char('[') => {
                if !self.snapshot.calendars.is_empty() {
                    self.focus_sidebar();
                    self.selected_calendar = self.selected_calendar.saturating_sub(1);
                }
            }
            KeyCode::Char(']') => {
                if !self.snapshot.calendars.is_empty() {
                    self.focus_sidebar();
                    self.selected_calendar =
                        (self.selected_calendar + 1).min(self.snapshot.calendars.len() - 1);
                }
            }
            KeyCode::Char('/') => return self.execute_action(UserAction::Search),
            KeyCode::Char(':') => self.enter_modal(Modal::Palette(QueryList::default())),
            KeyCode::Char('n') => return self.execute_action(UserAction::CreateEvent),
            KeyCode::Char('a') => return self.execute_action(UserAction::QuickAdd),
            KeyCode::Char('D') => {
                return self.selected_event_action(UserAction::DuplicateEvent);
            }
            KeyCode::Char('e') => return self.selected_event_action(UserAction::EditEvent),
            KeyCode::Char('d') => return self.selected_event_action(UserAction::DeleteEvent),
            KeyCode::Char('u') => return self.execute_action(UserAction::Undo),
            KeyCode::Char('r') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                return self.execute_action(UserAction::Redo);
            }
            KeyCode::Char('h') if key.modifiers.contains(KeyModifiers::ALT) => {
                return self.move_selected_event(-1, 0);
            }
            KeyCode::Char('l') if key.modifiers.contains(KeyModifiers::ALT) => {
                return self.move_selected_event(1, 0);
            }
            KeyCode::Char('j') if key.modifiers.contains(KeyModifiers::ALT) => {
                return self.move_selected_event(0, i64::from(self.config.event.move_step_minutes));
            }
            KeyCode::Char('k') if key.modifiers.contains(KeyModifiers::ALT) => {
                return self
                    .move_selected_event(0, -i64::from(self.config.event.move_step_minutes));
            }
            KeyCode::Char('J') => {
                return self.resize_selected_event(i64::from(self.config.event.move_step_minutes));
            }
            KeyCode::Char('K') => {
                return self.resize_selected_event(-i64::from(self.config.event.move_step_minutes));
            }
            KeyCode::Char('r') => return self.execute_action(UserAction::Refresh),
            KeyCode::Char('R') => return self.execute_action(UserAction::RetryVisibleRange),
            KeyCode::Char('?') => self.enter_modal(Modal::Help { scroll: 0 }),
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
                    self.view = View::Agenda;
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

    pub(super) fn selected_event_action(
        &mut self,
        action: impl FnOnce(String) -> UserAction,
    ) -> Option<AppCommand> {
        let Some(event) = self.selected_event_ref() else {
            self.set_error("Select an event first");
            return None;
        };
        self.execute_action(action(event.id.clone()))
    }

    fn details_event_action(
        &mut self,
        action: impl FnOnce(String) -> UserAction,
    ) -> Option<AppCommand> {
        let Some(event) = self.details_event_ref().cloned() else {
            self.set_error("Event no longer exists");
            return None;
        };
        self.execute_action(action(event.id))
    }

    fn action_event(&mut self, id: &str) -> Option<Event> {
        let event = self
            .visible_events()
            .into_iter()
            .find(|event| event.id == id)
            .cloned();
        if event.is_none() {
            self.set_error("Event no longer exists");
        }
        event
    }

    pub fn execute_action(&mut self, action: UserAction) -> Option<AppCommand> {
        self.execute_action_at(action, self.clock.today())
    }

    fn execute_action_at(&mut self, action: UserAction, today: NaiveDate) -> Option<AppCommand> {
        match action {
            UserAction::CreateEvent => self.begin_new_form(),
            UserAction::QuickAdd => self.begin_quick_add(),
            UserAction::EditEvent(id) => {
                let event = self.action_event(&id)?;
                self.begin_edit_event(event);
            }
            UserAction::DuplicateEvent(id) => {
                let event = self.action_event(&id)?;
                self.begin_duplicate_event(&event);
            }
            UserAction::DeleteEvent(id) => {
                let event = self.action_event(&id)?;
                self.begin_delete_event(event);
            }
            UserAction::MoveEvent { event_id, target } => {
                let event = self.action_event(&event_id)?;
                return self.begin_move_event(event, target, None);
            }
            UserAction::Search => self.enter_modal(Modal::Search(QueryList::default())),
            UserAction::OpenDateJump => {
                // The palette below shows all commands again when the date jump closes.
                if let Some(Modal::Palette(palette)) = self.modal_mut() {
                    palette.query.clear();
                }
                self.enter_modal(Modal::DateJump(String::new()));
            }
            UserAction::GoToDate(date) => {
                self.agenda_anchor = AgendaAnchor::Selection;
                self.active_date = date;
                self.clear_event_selection();
                self.reset_timeline_viewport_if_needed();
                self.close_all_modals();
                self.set_notice(format!("Loading {}…", date.format("%B %Y")));
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            UserAction::Today => {
                return Some(self.go_to_today_at(today).into());
            }
            UserAction::ChangeView(view) => {
                self.set_view(view);
                self.close_all_modals();
                return Some(WorkerCommand::EnsureRange(self.visible_range_request()).into());
            }
            UserAction::Refresh => {
                self.close_all_modals();
                return Some(WorkerCommand::Refresh.into());
            }
            UserAction::RetryVisibleRange => {
                self.close_all_modals();
                return Some(WorkerCommand::RefreshRange(self.visible_range_request()).into());
            }
            UserAction::ToggleSidebar => self.toggle_sidebar(),
            UserAction::Undo => return self.execute_history(true).map(AppCommand::from),
            UserAction::Redo => return self.execute_history(false).map(AppCommand::from),
        }
        None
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
mod tests {
    use super::*;
    use crate::{
        app::{
            palette::PaletteCommand,
            test_support::{app_with_mock_events, key},
        },
        config::Config,
        hit_test::CalendarHitTarget,
        model::{EventSpan, Snapshot},
    };

    #[tokio::test]
    async fn keyboard_palette_and_details_dispatch_the_same_event_action() {
        let (mut keyboard, _) = app_with_mock_events().await;
        keyboard.selected_event = 0;
        keyboard.handle_key(key('e'));
        assert_eq!(keyboard.mode(), Mode::RecurringEditScope);

        let (mut palette, _) = app_with_mock_events().await;
        palette.selected_event = 0;
        palette.handle_key(key(':'));
        palette.execute_palette(PaletteCommand::EditEvent);
        assert_eq!(palette.mode(), Mode::RecurringEditScope);

        let (mut details, _) = app_with_mock_events().await;
        details.selected_event = 0;
        details.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        details.handle_key(key('e'));
        assert_eq!(details.mode(), Mode::RecurringEditScope);

        assert_eq!(keyboard.recurring_mutation(), palette.recurring_mutation());
        assert_eq!(keyboard.recurring_mutation(), details.recurring_mutation());
    }

    #[tokio::test]
    async fn keyboard_palette_and_details_dispatch_the_same_delete_workflow() {
        // Use a non-recurring event so every source reaches the shared delete
        // confirmation rather than stopping at a recurrence-scope chooser.
        let (mut keyboard, _) = app_with_mock_events().await;
        keyboard.selected_event = 1;
        let event_id = keyboard.selected_event_ref().unwrap().id.clone();
        keyboard.handle_key(key('d'));

        let (mut palette, _) = app_with_mock_events().await;
        palette.selected_event = 1;
        palette.handle_key(key(':'));
        palette.execute_palette(PaletteCommand::DeleteEvent);

        let (mut details, _) = app_with_mock_events().await;
        details.selected_event = 1;
        details.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        details.handle_key(key('d'));

        for app in [&keyboard, &palette, &details] {
            assert_eq!(app.mode(), Mode::Delete);
            let flow = app.delete_flow().unwrap();
            assert_eq!(flow.event_id, event_id);
            assert_eq!(flow.span(), EventSpan::ThisEvent);
            assert_eq!(flow.recurrence_scope, None);
        }
    }

    #[tokio::test]
    async fn action_dispatcher_rejects_a_stale_event_identity() {
        let (mut app, _) = app_with_mock_events().await;
        app.execute_action(UserAction::DeleteEvent("removed-event".into()));

        assert_eq!(app.mode(), Mode::Normal);
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Event no longer exists")
        );

        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        app.snapshot
            .calendars
            .iter_mut()
            .find(|calendar| calendar.id == event.calendar_id)
            .unwrap()
            .is_writable = false;
        assert!(!app.start_drag_session(
            event.id.clone(),
            CalendarHitTarget::ExistingEvent { event_id: event.id },
        ));
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("This calendar is read-only")
        );
    }

    #[test]
    fn help_is_modal_scrollable_and_does_not_leak_normal_mode_actions() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.handle_key(key('?'));
        assert_eq!(app.mode(), Mode::Help);
        app.handle_key(key('j'));
        assert_eq!(app.help_scroll(), Some(1));
        app.handle_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
        assert!(app.help_scroll().is_some_and(|scroll| scroll >= 9));
        // `n` is a normal-mode command, not a Help action.
        app.handle_key(key('n'));
        assert_eq!(app.mode(), Mode::Help);
        assert!(app.event_form().is_none());
        app.handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
        assert_eq!(app.help_scroll(), Some(u16::MAX));
        app.handle_key(key('?'));
        assert_eq!(app.mode(), Mode::Normal);
    }
}
