//! The command palette: its commands, its entries and their execution.

use crate::{
    app::{App, AppCommand, Modal, action::UserAction, alarm_editor::AlarmEditorState},
    model::Event,
};

impl App {
    /// Gives the entries for the query of the open palette, or every entry without a palette.
    pub fn palette_entries(&self) -> Vec<PaletteEntry> {
        match self.modal() {
            Some(Modal::Palette(palette)) => self.palette_entries_for(palette.query.text()),
            _ => self.palette_entries_for(""),
        }
    }

    /// Gives the entries that match `query`, so that a test can filter without a palette.
    pub fn palette_entries_for(&self, query: &str) -> Vec<PaletteEntry> {
        let query = query.to_ascii_lowercase();
        // The selected event comes from a sorted list. One lookup serves every entry.
        let selected = self.selected_event_ref();
        PaletteCommand::ALL
            .into_iter()
            .filter(|command| query.is_empty() || command.matches_query(&query))
            .map(|command| {
                let unavailable_reason = self.palette_unavailable_reason(command, selected);
                PaletteEntry {
                    command,
                    unavailable_reason,
                }
            })
            .collect()
    }

    /// Tells why `command` cannot run now, so that the palette shows the reason next to it.
    fn palette_unavailable_reason(
        &self,
        command: PaletteCommand,
        selected: Option<&Event>,
    ) -> Option<&'static str> {
        match command {
            PaletteCommand::NewEvent | PaletteCommand::InsertEvent => (!self
                .snapshot
                .calendars
                .iter()
                .any(|calendar| calendar.is_writable))
            .then_some("No writable calendars are available"),
            // A read-only event opens the editor in its read-only state.
            PaletteCommand::EditEvent => selected.is_none().then_some("Select an event first"),
            PaletteCommand::DeleteEvent => self.event_mutation_unavailable_reason(selected),
            PaletteCommand::DuplicateEvent => self
                .event_mutation_unavailable_reason(selected)
                .or_else(|| {
                    selected
                        .is_some_and(|event| {
                            AlarmEditorState::from_existing(&event.alarms).is_protected()
                        })
                        .then_some(
                            "This event has custom/protected alarms and cannot be duplicated",
                        )
                }),
            PaletteCommand::Undo => self.history_available_reason(true),
            PaletteCommand::Redo => self.history_available_reason(false),
            _ => None,
        }
    }

    /// Tells why a change of the selected event cannot run: no selection or a read-only
    /// calendar.
    fn event_mutation_unavailable_reason(&self, selected: Option<&Event>) -> Option<&'static str> {
        let Some(event) = selected else {
            return Some("Select an event first");
        };
        (!self
            .calendar(&event.calendar_id)
            .is_some_and(|calendar| calendar.is_writable))
        .then_some("This calendar is read-only")
    }

    /// Runs a palette command through the same action as its key.
    pub(super) fn execute_palette(&mut self, command: PaletteCommand) -> Option<AppCommand> {
        let action = match command {
            PaletteCommand::Today => UserAction::Today,
            PaletteCommand::GoToDate => UserAction::OpenDateJump,
            PaletteCommand::NewEvent => UserAction::CreateEvent,
            PaletteCommand::InsertEvent => UserAction::InsertEvent,
            PaletteCommand::EditEvent => return self.selected_event_action(UserAction::EditEvent),
            PaletteCommand::DuplicateEvent => {
                return self.selected_event_action(UserAction::DuplicateEvent);
            }
            PaletteCommand::DeleteEvent => {
                return self.selected_event_action(UserAction::DeleteEvent);
            }
            PaletteCommand::Undo => UserAction::Undo,
            PaletteCommand::Redo => UserAction::Redo,
            PaletteCommand::Search => UserAction::Search,
            PaletteCommand::Refresh => UserAction::Refresh,
            PaletteCommand::RetryVisibleRange => UserAction::RetryVisibleRange,
            PaletteCommand::CalendarManager => UserAction::OpenCalendarManager,
            PaletteCommand::ZoomIn => UserAction::ZoomIn,
            PaletteCommand::ZoomOut => UserAction::ZoomOut,
        };
        self.execute_action(action)
    }
}

/// A command of the palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteCommand {
    /// Moves the view to today.
    Today,
    /// Opens the date jump.
    GoToDate,
    /// Opens the event editor for a new event.
    NewEvent,
    /// Opens the insert line for a new event.
    InsertEvent,
    /// Opens the event editor for the selected event.
    EditEvent,
    /// Copies the selected event.
    DuplicateEvent,
    /// Deletes the selected event.
    DeleteEvent,
    /// Reverts the last change.
    Undo,
    /// Applies the last reverted change again.
    Redo,
    /// Opens the search of events.
    Search,
    /// Loads the calendars and the visible range again.
    Refresh,
    /// Sends the failed request for the visible range again.
    RetryVisibleRange,
    /// Opens the Calendar Manager.
    CalendarManager,
    /// Shows fewer days.
    ZoomIn,
    /// Shows more days.
    ZoomOut,
}

impl PaletteCommand {
    /// Every command in the order of the palette.
    pub const ALL: [Self; 15] = [
        Self::Today,
        Self::GoToDate,
        Self::NewEvent,
        Self::InsertEvent,
        Self::EditEvent,
        Self::DuplicateEvent,
        Self::DeleteEvent,
        Self::Undo,
        Self::Redo,
        Self::Search,
        Self::Refresh,
        Self::RetryVisibleRange,
        Self::CalendarManager,
        Self::ZoomIn,
        Self::ZoomOut,
    ];

    /// Gives the text of the palette row.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Today => "Go to today",
            Self::GoToDate => "Go to date",
            Self::NewEvent => "New event",
            Self::InsertEvent => "Insert event",
            Self::EditEvent => "Edit selected event",
            Self::DuplicateEvent => "Duplicate selected event",
            Self::DeleteEvent => "Delete selected event",
            Self::Undo => "Undo",
            Self::Redo => "Redo",
            Self::Search => "Search events",
            Self::Refresh => "Refresh calendars",
            Self::RetryVisibleRange => "Retry visible range",
            Self::CalendarManager => "Calendar Manager",
            Self::ZoomIn => "Zoom in",
            Self::ZoomOut => "Zoom out",
        }
    }

    /// Gives the key of the command, or an empty text. The palette and the Help read the key
    /// from here, so that both show the same key.
    pub const fn key_hint(self) -> &'static str {
        match self {
            Self::Today => "gg / t",
            Self::GoToDate => "",
            Self::NewEvent => "n",
            Self::InsertEvent => "i / a",
            Self::EditEvent => "e",
            Self::DuplicateEvent => "D",
            Self::DeleteEvent => "d",
            Self::Undo => "u",
            Self::Redo => "Ctrl-R",
            Self::Search => "/",
            Self::Refresh => "r",
            Self::RetryVisibleRange => "R",
            Self::CalendarManager => "m",
            Self::ZoomIn => "+",
            Self::ZoomOut => "-",
        }
    }

    /// Matches the lowercase query with the label or with the other words of the command.
    fn matches_query(self, query: &str) -> bool {
        self.label().to_ascii_lowercase().contains(query)
            || match self {
                Self::Today => "today",
                Self::GoToDate => "jump date",
                Self::NewEvent => "create event",
                Self::InsertEvent => "insert line add event",
                Self::EditEvent => "edit",
                Self::DuplicateEvent => "duplicate copy",
                Self::DeleteEvent => "delete remove",
                Self::Undo => "undo revert",
                Self::Redo => "redo repeat",
                Self::Search => "find search",
                Self::Refresh => "reload refresh",
                Self::RetryVisibleRange => "retry range",
                Self::CalendarManager => "calendars visibility show hide rename color",
                Self::ZoomIn => "zoom closer fewer days",
                Self::ZoomOut => "zoom wider more days",
            }
            .contains(query)
    }
}

/// One row of the palette: a command and whether it can run now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PaletteEntry {
    /// The command that the row runs.
    pub command: PaletteCommand,
    unavailable_reason: Option<&'static str>,
}

impl PaletteEntry {
    /// Tells whether the command can run now.
    pub const fn enabled(self) -> bool {
        self.unavailable_reason.is_none()
    }

    /// Gives the reason why the command cannot run now.
    pub fn unavailable_reason(self) -> &'static str {
        self.unavailable_reason
            .unwrap_or("This command is unavailable")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{Mode, QueryList, WorkerCommand, test_support::app_with_mock_events};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use jiff::ToSpan as _;

    #[tokio::test]
    async fn command_palette_filters_actions_and_disables_event_mutations_without_selection() {
        let (mut app, _) = app_with_mock_events().await;
        app.snapshot.events.clear();
        let entries = app.palette_entries_for("edit");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].command, PaletteCommand::EditEvent);
        assert!(!entries[0].enabled());
        assert_eq!(entries[0].unavailable_reason(), "Select an event first");

        app.enter_modal(Modal::Palette(QueryList {
            query: "edit".into(),
            ..QueryList::default()
        }));
        app.handle_palette(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Palette);
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Select an event first")
        );
    }

    #[tokio::test]
    async fn command_palette_reuses_existing_event_and_recurring_flows() {
        let (mut app, _) = app_with_mock_events().await;

        assert!(
            app.palette_entries_for("create")
                .iter()
                .any(|entry| entry.command == PaletteCommand::NewEvent && entry.enabled())
        );
        app.execute_palette(PaletteCommand::NewEvent);
        assert_eq!(app.mode(), Mode::Form);

        app.close_all_modals();
        app.selected_event = 0;
        app.execute_palette(PaletteCommand::EditEvent);
        assert_eq!(app.mode(), Mode::RecurringEditScope);

        app.close_all_modals();
        app.execute_palette(PaletteCommand::DeleteEvent);
        assert_eq!(app.mode(), Mode::RecurringDeleteScope);

        app.close_all_modals();
        app.selected_event = 1;
        app.execute_palette(PaletteCommand::DuplicateEvent);
        assert_eq!(app.mode(), Mode::Form);
    }

    #[tokio::test]
    async fn command_palette_respects_read_only_calendar_permissions() {
        let (mut app, _) = app_with_mock_events().await;
        app.snapshot
            .calendars
            .iter_mut()
            .find(|calendar| calendar.id == "work")
            .unwrap()
            .is_writable = false;
        app.selected_event = 0;

        // The edit opens the read-only editor, so only the changes are unavailable.
        let edit = app
            .palette_entries()
            .into_iter()
            .find(|entry| entry.command == PaletteCommand::EditEvent)
            .unwrap();
        assert!(edit.enabled());
        for command in [PaletteCommand::DuplicateEvent, PaletteCommand::DeleteEvent] {
            let entry = app
                .palette_entries()
                .into_iter()
                .find(|entry| entry.command == command)
                .unwrap();
            assert!(!entry.enabled());
            assert_eq!(entry.unavailable_reason(), "This calendar is read-only");
        }
    }

    #[test]
    fn palette_key_hints_match_effective_keyboard_actions() {
        assert_eq!(PaletteCommand::NewEvent.key_hint(), "n");
        assert_eq!(PaletteCommand::Search.key_hint(), "/");
        assert_eq!(PaletteCommand::ZoomIn.key_hint(), "+");
        assert_eq!(PaletteCommand::ZoomOut.key_hint(), "-");
        assert_eq!(PaletteCommand::InsertEvent.key_hint(), "i / a");
        assert_eq!(PaletteCommand::RetryVisibleRange.key_hint(), "R");
    }

    #[tokio::test]
    async fn the_palette_runs_the_navigation_and_the_refresh_commands_as_their_keys() {
        let (mut app, _) = app_with_mock_events().await;
        let today = app.clock.today();
        app.active_date = today + 30.days();
        assert!(matches!(
            app.execute_palette(PaletteCommand::Today),
            Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
        ));
        assert_eq!(app.active_date, today);

        assert!(app.execute_palette(PaletteCommand::Redo).is_none());
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Nothing to redo")
        );

        assert!(app.execute_palette(PaletteCommand::Search).is_none());
        assert_eq!(app.mode(), Mode::Search);

        assert!(matches!(
            app.execute_palette(PaletteCommand::Refresh),
            Some(AppCommand::Worker(WorkerCommand::Refresh))
        ));
        assert_eq!(app.mode(), Mode::Normal, "a refresh closes the overlays");

        assert!(matches!(
            app.execute_palette(PaletteCommand::RetryVisibleRange),
            Some(AppCommand::Worker(WorkerCommand::RefreshRange(_)))
        ));
    }
}
