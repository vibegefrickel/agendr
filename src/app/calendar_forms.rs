//! The calendar manager and its create, rename, color and delete forms.

use crate::{
    app::{App, AppCommand, Modal, Mode, history::MutationState, worker::WorkerCommand},
    model::{
        CalendarCapabilities, CalendarError, CalendarInfo, CalendarSource, CreateCalendarRequest,
        DeleteCalendarRequest, RenameCalendarRequest, SetCalendarColorRequest,
    },
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    pub(super) fn handle_calendars(&mut self, key: KeyEvent) -> Option<AppCommand> {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_all_modals(),
            KeyCode::Char('c') => {
                self.sidebar_visible = false;
                self.close_all_modals();
            }
            KeyCode::Char('j') | KeyCode::Down => {
                if !self.snapshot.calendars.is_empty() {
                    self.selected_calendar =
                        (self.selected_calendar + 1).min(self.snapshot.calendars.len() - 1);
                }
            }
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

    pub(crate) fn open_calendar_manager(&mut self) {
        self.pending_prefix = None;
        self.sidebar_visible = false;
        self.selected_calendar = self
            .selected_calendar
            .min(self.snapshot.calendars.len().saturating_sub(1));
        self.reset_modals_to(Modal::CalendarManager);
    }

    pub(super) fn handle_calendar_manager(&mut self, key: KeyEvent) -> Option<AppCommand> {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q') => self.close_all_modals(),
            KeyCode::Char('j') | KeyCode::Down => {
                if !self.snapshot.calendars.is_empty() {
                    self.selected_calendar =
                        (self.selected_calendar + 1).min(self.snapshot.calendars.len() - 1);
                }
            }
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
            _ => {}
        }
        None
    }

    pub(super) fn handle_calendar_manager_details(&mut self, key: KeyEvent) -> Option<AppCommand> {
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

    fn open_calendar_create(&mut self) {
        if self.calendar_sources.is_empty() {
            self.set_error("Calendar sources are unavailable; refresh and try again");
            return;
        }
        self.mutation_state = MutationState::Idle;
        self.enter_modal(Modal::CalendarCreate(CalendarForm::new()));
    }

    pub(super) fn handle_calendar_create(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let Some(Modal::CalendarCreate(form)) = self.modal_stack.last_mut() else {
            return None;
        };
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            if self.mutation_state == MutationState::Saving {
                return None;
            }
            return match form.to_request(&self.calendar_sources) {
                Ok(request) => {
                    self.mutation_state = MutationState::Saving;
                    Some(WorkerCommand::CreateCalendar(request).into())
                }
                Err(error) => {
                    self.set_error(error);
                    None
                }
            };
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
    pub(super) fn handle_calendar_edit(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let Some(Modal::CalendarEdit(form)) = self.modal_stack.last_mut() else {
            return None;
        };
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            if self.mutation_state == MutationState::Saving {
                return None;
            }
            return match form.to_command() {
                Ok(command) => {
                    self.mutation_state = MutationState::Saving;
                    Some(command.into())
                }
                Err(error) => {
                    self.set_error(error);
                    None
                }
            };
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

    pub(super) fn handle_calendar_delete_confirm(&mut self, key: KeyEvent) -> Option<AppCommand> {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarFormField {
    Title,
    Color,
    Source,
}

impl CalendarFormField {
    pub const ALL: [Self; 3] = [Self::Title, Self::Color, Self::Source];

    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Color => "Color",
            Self::Source => "Source",
        }
    }
}

#[derive(Debug, Clone)]
pub struct CalendarForm {
    pub title: String,
    pub color: String,
    pub source_index: Option<usize>,
    pub selected: usize,
}

impl Default for CalendarForm {
    fn default() -> Self {
        Self::new()
    }
}

impl CalendarForm {
    pub fn new() -> Self {
        Self {
            title: String::new(),
            color: "#5E9EFF".into(),
            // A source is deliberately not preselected: a calendar must be
            // created in an explicitly chosen stable source ID.
            source_index: None,
            selected: 0,
        }
    }

    pub fn field(&self) -> CalendarFormField {
        CalendarFormField::ALL[self.selected]
    }

    pub fn next_field(&mut self) {
        self.selected = (self.selected + 1) % CalendarFormField::ALL.len();
    }

    pub fn previous_field(&mut self) {
        self.selected =
            (self.selected + CalendarFormField::ALL.len() - 1) % CalendarFormField::ALL.len();
    }

    pub fn is_choice(&self) -> bool {
        self.field() == CalendarFormField::Source
    }

    /// Gives the text of the selected field.
    pub fn value(&self, sources: &[CalendarSource]) -> String {
        self.value_of(self.field(), sources)
    }

    /// Gives the text of any field, so that the renderer needs no copy of the form per row.
    pub fn value_of(&self, field: CalendarFormField, sources: &[CalendarSource]) -> String {
        match field {
            CalendarFormField::Title => self.title.clone(),
            CalendarFormField::Color => self.color.clone(),
            CalendarFormField::Source => self
                .source_index
                .and_then(|index| sources.get(index))
                .map_or_else(
                    || "Select a source".into(),
                    |source| format!("{} ({})", source.title, source.source_type),
                ),
        }
    }

    pub fn push(&mut self, character: char) {
        match self.field() {
            CalendarFormField::Title => self.title.push(character),
            CalendarFormField::Color => self.color.push(character),
            CalendarFormField::Source => {}
        }
    }

    pub fn backspace(&mut self) {
        match self.field() {
            CalendarFormField::Title => {
                self.title.pop();
            }
            CalendarFormField::Color => {
                self.color.pop();
            }
            CalendarFormField::Source => {}
        }
    }

    pub fn adjust(&mut self, direction: i32, sources: &[CalendarSource]) {
        if !self.is_choice() || sources.is_empty() {
            return;
        }
        let current = self
            .source_index
            .unwrap_or_else(|| if direction < 0 { sources.len() - 1 } else { 0 });
        self.source_index = Some(if direction < 0 {
            (current + sources.len() - 1) % sources.len()
        } else if self.source_index.is_none() {
            current
        } else {
            (current + 1) % sources.len()
        });
    }

    pub fn to_request(&self, sources: &[CalendarSource]) -> Result<CreateCalendarRequest, String> {
        if self.title.trim().is_empty() {
            return Err("Calendar title is required".into());
        }
        if !is_hex_color(&self.color) {
            return Err("Calendar color must use #RRGGBB".into());
        }
        let source = self
            .source_index
            .and_then(|index| sources.get(index))
            .ok_or("Select a calendar source")?;
        Ok(CreateCalendarRequest {
            title: self.title.trim().into(),
            color: self.color.clone(),
            source_id: source.id.clone(),
        })
    }
}

/// Shares the `#RRGGBB` check between the create and the color forms.
fn is_hex_color(color: &str) -> bool {
    crate::model::parse_hex_color(color).is_some()
}

/// The four calendar changes, so that one handler applies the worker result of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CalendarChange {
    Create,
    Rename,
    Color,
    Delete,
}

impl CalendarChange {
    /// Gives the mode of the form that sends this change.
    fn form_mode(self) -> Mode {
        match self {
            Self::Create => Mode::CalendarCreate,
            Self::Rename => Mode::CalendarRename,
            Self::Color => Mode::CalendarColor,
            Self::Delete => Mode::CalendarDeleteConfirm,
        }
    }

    /// Gives the status text after the provider accepted the change.
    fn success_message(self) -> &'static str {
        match self {
            Self::Create => "Calendar created",
            Self::Rename => "Calendar renamed",
            Self::Color => "Calendar color updated",
            Self::Delete => "Calendar deleted",
        }
    }

    /// Gives the status text for a provider error. Each change knows other errors.
    fn error_message(self, error: &CalendarError) -> &'static str {
        match self {
            Self::Create => match error {
                CalendarError::InvalidTitle => "Calendar title is required",
                CalendarError::InvalidColor => "Calendar color must use #RRGGBB",
                CalendarError::SourceNotFound => "Selected calendar source was not found",
                CalendarError::PermissionDenied => "Calendar access was denied",
                CalendarError::Unsupported => "Calendar creation is not supported",
                CalendarError::SourceUnavailable => "Selected calendar source is unavailable",
                _ => "Calendar could not be created",
            },
            Self::Rename => match error {
                CalendarError::InvalidTitle => "Calendar title is required",
                CalendarError::NotFound => "Calendar was not found",
                CalendarError::PermissionDenied => "Calendar access was denied",
                CalendarError::CannotModifyMetadata => {
                    "This calendar's metadata cannot be modified"
                }
                CalendarError::Unsupported => "Calendar renaming is not supported",
                _ => "Calendar could not be renamed",
            },
            Self::Color => match error {
                CalendarError::InvalidColor => "Calendar color must use #RRGGBB",
                CalendarError::NotFound => "Calendar was not found",
                CalendarError::PermissionDenied => "Calendar access was denied",
                CalendarError::CannotModifyMetadata => "Calendar metadata is read-only",
                CalendarError::Unsupported => "Calendar color changes are not supported",
                _ => "Calendar color could not be updated",
            },
            Self::Delete => match error {
                CalendarError::NotFound => "Calendar no longer exists",
                CalendarError::PermissionDenied
                | CalendarError::CannotDelete
                | CalendarError::ReadOnly => "Calendar deletion is not permitted",
                CalendarError::Unsupported => "Calendar deletion is not supported",
                _ => "Calendar could not be deleted",
            },
        }
    }
}

impl App {
    /// Closes the form of a confirmed calendar change and selects its calendar, if it has one.
    /// Only the form that sent the change closes.
    pub(super) fn apply_calendar_success(
        &mut self,
        change: CalendarChange,
        calendar_id: Option<String>,
    ) {
        if let Some(id) = calendar_id {
            self.pending_calendar_selection = Some(id);
        }
        if self.calendar_change_form_is_open(change) {
            self.mutation_state = MutationState::Idle;
            self.reset_modals_to(Modal::CalendarManager);
        }
        self.set_notice(change.success_message());
    }

    /// Keeps the form of a failed change open for a retry. A failed delete closes its
    /// confirmation and goes back to the calendar manager.
    pub(super) fn apply_calendar_failure(&mut self, change: CalendarChange, error: &CalendarError) {
        if self.calendar_change_form_is_open(change) {
            self.mutation_state = MutationState::Failed;
            if change == CalendarChange::Delete {
                self.reset_modals_to(Modal::CalendarManager);
            }
        }
        self.set_error(change.error_message(error));
    }

    /// Tells whether the form that sent `change` is still on top. A calendar change has no
    /// session. Each form open resets the state to `Idle`, so a reopened form is not the sender.
    fn calendar_change_form_is_open(&self, change: CalendarChange) -> bool {
        self.mode() == change.form_mode()
            && matches!(
                self.mutation_state,
                MutationState::Saving | MutationState::Deleting
            )
    }
}

/// The calendar attribute that a one-line calendar form edits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalendarAttribute {
    Title,
    Color,
}

impl CalendarAttribute {
    /// Gives the mode of the form that edits this attribute.
    pub fn mode(self) -> Mode {
        match self {
            Self::Title => Mode::CalendarRename,
            Self::Color => Mode::CalendarColor,
        }
    }

    /// Tells whether the backend can change this attribute at all.
    fn is_supported(self, capabilities: &CalendarCapabilities) -> bool {
        match self {
            Self::Title => capabilities.can_update,
            Self::Color => capabilities.can_change_color,
        }
    }

    /// Gives the error for a calendar whose metadata is read-only.
    fn read_only_message(self) -> &'static str {
        match self {
            Self::Title => "This calendar's metadata cannot be modified",
            Self::Color => "Calendar metadata is read-only",
        }
    }
}

/// The rename and the color form: one text value of one calendar.
#[derive(Debug, Clone)]
pub struct CalendarTextForm {
    pub calendar_id: String,
    pub attribute: CalendarAttribute,
    /// The title or the color text.
    pub value: String,
}

impl CalendarTextForm {
    /// Starts the form with the current value of the calendar.
    pub fn new(calendar: &CalendarInfo, attribute: CalendarAttribute) -> Self {
        Self {
            calendar_id: calendar.id.clone(),
            attribute,
            value: match attribute {
                CalendarAttribute::Title => calendar.title.clone(),
                CalendarAttribute::Color => calendar.color.clone(),
            },
        }
    }

    /// Validates the value and gives the worker command that changes the calendar.
    pub fn to_command(&self) -> Result<WorkerCommand, String> {
        let calendar_id = self.calendar_id.clone();
        match self.attribute {
            CalendarAttribute::Title => {
                if self.value.trim().is_empty() {
                    return Err("Calendar title is required".into());
                }
                Ok(WorkerCommand::RenameCalendar(RenameCalendarRequest {
                    calendar_id,
                    title: self.value.trim().into(),
                }))
            }
            CalendarAttribute::Color => {
                if !is_hex_color(&self.value) {
                    return Err("Calendar color must use #RRGGBB".into());
                }
                Ok(WorkerCommand::SetCalendarColor(SetCalendarColorRequest {
                    calendar_id,
                    color: self.value.to_ascii_uppercase(),
                }))
            }
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarDeleteConfirmation {
    pub calendar_id: String,
    pub title: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::worker::WorkerUpdate,
        backend::CalendarBackend,
        config::Config,
        model::{AuthorizationStatus, CalendarPermissions, DeleteCalendarResponse, Snapshot},
    };
    use chrono::Utc;

    #[tokio::test]
    async fn calendar_manager_preserves_calendar_selection_by_stable_id() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars: calendars.clone(),
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: Some(Utc::now()),
            },
        );
        app.selected_calendar = calendars
            .iter()
            .position(|calendar| calendar.id == "shared")
            .unwrap();
        app.handle_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::CalendarManager);

        let mut refreshed = calendars;
        refreshed.reverse();
        app.apply_update(WorkerUpdate::Snapshot(Snapshot {
            calendars: refreshed,
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Utc::now()),
        }));
        assert_eq!(app.snapshot.calendars[app.selected_calendar].id, "shared");

        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::CalendarManagerDetails);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::CalendarManager);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Normal);
    }

    #[tokio::test]
    async fn calendar_manager_clears_removed_calendar_selection_safely() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars: calendars.clone(),
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: Some(Utc::now()),
            },
        );
        app.selected_calendar = calendars
            .iter()
            .position(|calendar| calendar.id == "calendar-delete-test")
            .unwrap();
        app.reset_modals_to(Modal::CalendarManager);
        app.apply_update(WorkerUpdate::Snapshot(Snapshot {
            calendars: calendars
                .into_iter()
                .filter(|calendar| calendar.id != "calendar-delete-test")
                .collect(),
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Utc::now()),
        }));
        assert!(app.selected_calendar < app.snapshot.calendars.len());
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Selected calendar was removed")
        );
    }

    #[test]
    fn calendar_manager_receives_backend_capabilities_without_actions() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.apply_update(WorkerUpdate::CalendarCapabilities(CalendarCapabilities {
            can_list_sources: true,
            can_create: true,
            can_update: true,
            can_change_color: true,
            can_delete: true,
        }));
        assert!(app.calendar_capabilities.can_create);
        assert!(app.calendar_capabilities.can_update);
        assert!(app.calendar_capabilities.can_change_color);
        assert!(app.calendar_capabilities.can_delete);
        assert!(
            app.handle_key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::NONE))
                .is_none()
        );
        assert!(
            app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE))
                .is_none()
        );
        assert_eq!(app.mode(), Mode::CalendarManager);
    }

    #[test]
    fn calendar_create_form_is_capability_gated_and_preserves_failures() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.reset_modals_to(Modal::CalendarManager);
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
        assert!(app.calendar_form_mut().is_none());

        app.calendar_capabilities.can_create = true;
        app.calendar_sources = vec![CalendarSource {
            id: "source-test-1".into(),
            title: "Test Source".into(),
            source_type: "local".into(),
            is_writable: true,
        }];
        app.handle_key(KeyEvent::new(KeyCode::Char('c'), KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::CalendarCreate);
        assert!(
            app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
                .is_none()
        );
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Calendar title is required")
        );

        let form = app.calendar_form_mut().unwrap();
        form.title = "New Calendar".into();
        form.source_index = Some(0);
        let command = app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        assert!(matches!(
            command,
            Some(AppCommand::Worker(WorkerCommand::CreateCalendar(CreateCalendarRequest { source_id, .. })))
                if source_id == "source-test-1"
        ));
        app.apply_update(WorkerUpdate::CalendarCreateFailed(
            CalendarError::PermissionDenied,
        ));
        assert_eq!(app.mode(), Mode::CalendarCreate);
        assert_eq!(app.calendar_form_mut().unwrap().title, "New Calendar");
        assert_eq!(app.mutation_state, MutationState::Failed);
    }

    #[test]
    fn calendar_create_selects_the_created_calendar_after_metadata_refresh() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.enter_modal(Modal::CalendarCreate(CalendarForm::new()));
        app.mutation_state = MutationState::Saving;
        let created = CalendarInfo {
            id: "calendar-created".into(),
            source_id: "source-test-1".into(),
            permissions: CalendarPermissions::default(),
            title: "Created".into(),
            account: "Test".into(),
            provider: "Local".into(),
            color: "#336699".into(),
            is_writable: true,
            enabled: true,
        };
        app.apply_update(WorkerUpdate::CalendarCreateSucceeded(created.clone()));
        app.apply_update(WorkerUpdate::Snapshot(Snapshot {
            calendars: vec![created],
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Utc::now()),
        }));
        assert_eq!(app.mode(), Mode::CalendarManager);
        assert_eq!(
            app.snapshot.calendars[app.selected_calendar].id,
            "calendar-created"
        );
    }

    #[tokio::test]
    async fn calendar_rename_form_is_capability_and_permission_gated() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: Some(Utc::now()),
            },
        );
        app.reset_modals_to(Modal::CalendarManager);
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
        assert!(app.calendar_text_form_mut().is_none());

        app.calendar_capabilities.can_update = true;
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::CalendarRename);
        assert_eq!(app.calendar_text_form_mut().unwrap().value, "Work");
        app.calendar_text_form_mut().unwrap().value = "   ".into();
        assert!(
            app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
                .is_none()
        );
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Calendar title is required")
        );

        app.calendar_text_form_mut().unwrap().value = "Work Renamed".into();
        assert!(matches!(
            app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)),
            Some(AppCommand::Worker(WorkerCommand::RenameCalendar(RenameCalendarRequest { calendar_id, title })))
                if calendar_id == "work" && title == "Work Renamed"
        ));
        app.apply_update(WorkerUpdate::CalendarRenameFailed(
            CalendarError::CannotModifyMetadata,
        ));
        assert_eq!(app.mode(), Mode::CalendarRename);
        assert_eq!(app.calendar_text_form_mut().unwrap().value, "Work Renamed");

        app.reset_modals_to(Modal::CalendarManager);
        app.selected_calendar = app
            .snapshot
            .calendars
            .iter()
            .position(|calendar| calendar.id == "shared")
            .unwrap();
        app.handle_key(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
        assert!(app.calendar_text_form_mut().is_none());
        assert_eq!(app.mode(), Mode::CalendarManager);
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("This calendar's metadata cannot be modified")
        );
    }

    #[test]
    fn calendar_rename_selects_same_id_after_metadata_refresh() {
        let original = CalendarInfo {
            id: "work".into(),
            source_id: "mock-work".into(),
            permissions: CalendarPermissions {
                can_modify_metadata: true,
                ..CalendarPermissions::default()
            },
            title: "Work".into(),
            account: "Mock".into(),
            provider: "Mock".into(),
            color: "#336699".into(),
            is_writable: true,
            enabled: true,
        };
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars: vec![original.clone()],
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: Some(Utc::now()),
            },
        );
        app.enter_modal(Modal::CalendarEdit(CalendarTextForm::new(
            &original,
            CalendarAttribute::Title,
        )));
        app.mutation_state = MutationState::Saving;
        let mut renamed = original;
        renamed.title = "Work Renamed".into();
        app.apply_update(WorkerUpdate::CalendarRenameSucceeded(renamed.clone()));
        app.apply_update(WorkerUpdate::Snapshot(Snapshot {
            calendars: vec![renamed],
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Utc::now()),
        }));
        assert_eq!(app.mode(), Mode::CalendarManager);
        assert_eq!(app.snapshot.calendars[app.selected_calendar].id, "work");
        assert_eq!(
            app.snapshot.calendars[app.selected_calendar].title,
            "Work Renamed"
        );
    }

    #[tokio::test]
    async fn calendar_color_form_validates_and_preserves_typed_failures() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: Some(Utc::now()),
            },
        );
        app.reset_modals_to(Modal::CalendarManager);
        app.handle_key(KeyEvent::new(KeyCode::Char('C'), KeyModifiers::NONE));
        assert!(app.calendar_text_form_mut().is_none());

        app.calendar_capabilities.can_change_color = true;
        app.handle_key(KeyEvent::new(KeyCode::Char('C'), KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::CalendarColor);
        assert_eq!(app.calendar_text_form_mut().unwrap().value, "#4C8DFF");
        app.calendar_text_form_mut().unwrap().value = "red".into();
        assert!(
            app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
                .is_none()
        );
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Calendar color must use #RRGGBB")
        );

        app.calendar_text_form_mut().unwrap().value = "#336699".into();
        assert!(matches!(
            app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)),
            Some(AppCommand::Worker(WorkerCommand::SetCalendarColor(SetCalendarColorRequest { calendar_id, color })))
                if calendar_id == "work" && color == "#336699"
        ));
        app.apply_update(WorkerUpdate::CalendarColorFailed(
            CalendarError::PermissionDenied,
        ));
        assert_eq!(app.mode(), Mode::CalendarColor);
        assert_eq!(app.calendar_text_form_mut().unwrap().value, "#336699");

        app.reset_modals_to(Modal::CalendarManager);
        app.selected_calendar = app
            .snapshot
            .calendars
            .iter()
            .position(|calendar| calendar.id == "shared")
            .unwrap();
        app.handle_key(KeyEvent::new(KeyCode::Char('C'), KeyModifiers::NONE));
        assert!(app.calendar_text_form_mut().is_none());
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Calendar metadata is read-only")
        );
    }

    #[test]
    fn calendar_color_form_rejects_signed_hex_digits() {
        for color in ["#+f+f+f", "#-10000", "#+FF00F"] {
            let form = CalendarTextForm {
                calendar_id: "work".into(),
                attribute: CalendarAttribute::Color,
                value: color.into(),
            };
            assert_eq!(
                form.to_command().unwrap_err(),
                "Calendar color must use #RRGGBB",
                "{color:?}"
            );
            assert!(!is_hex_color(color), "{color:?}");
        }
        assert!(is_hex_color("#336699"));
    }

    #[test]
    fn calendar_color_keeps_selection_after_metadata_refresh() {
        let calendar = CalendarInfo {
            id: "work".into(),
            source_id: "mock-work".into(),
            permissions: CalendarPermissions {
                can_modify_metadata: true,
                ..CalendarPermissions::default()
            },
            title: "Work".into(),
            account: "Mock".into(),
            provider: "Mock".into(),
            color: "#4C8DFF".into(),
            is_writable: true,
            enabled: true,
        };
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars: vec![calendar.clone()],
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: Some(Utc::now()),
            },
        );
        app.reset_modals_to(Modal::CalendarManager);
        app.enter_modal(Modal::CalendarEdit(CalendarTextForm::new(
            &calendar,
            CalendarAttribute::Color,
        )));
        app.mutation_state = MutationState::Saving;
        let mut updated = calendar;
        updated.color = "#FF5500".into();
        app.apply_update(WorkerUpdate::CalendarColorSucceeded(updated.clone()));
        app.apply_update(WorkerUpdate::Snapshot(Snapshot {
            calendars: vec![updated],
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Utc::now()),
        }));
        assert_eq!(app.mode(), Mode::CalendarManager);
        assert_eq!(app.snapshot.calendars[app.selected_calendar].id, "work");
        assert_eq!(
            app.snapshot.calendars[app.selected_calendar].color,
            "#FF5500"
        );
    }

    #[tokio::test]
    async fn calendar_delete_is_capability_permission_gated_and_requires_y_confirmation() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: Some(Utc::now()),
            },
        );
        app.reset_modals_to(Modal::CalendarManager);
        app.selected_calendar = app
            .snapshot
            .calendars
            .iter()
            .position(|calendar| calendar.id == "calendar-delete-test")
            .unwrap();

        app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::CalendarManager);
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Calendar deletion is not supported")
        );

        app.calendar_capabilities.can_delete = true;
        app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::CalendarDeleteConfirm);
        assert!(
            app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
                .is_none()
        );
        assert_eq!(app.mode(), Mode::CalendarDeleteConfirm);
        app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::CalendarManager);

        app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::CalendarManager);

        app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
        let command = app.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE));
        assert!(matches!(
            command,
            Some(AppCommand::Worker(WorkerCommand::DeleteCalendar(DeleteCalendarRequest { calendar_id })))
                if calendar_id == "calendar-delete-test"
        ));
        assert_eq!(app.mutation_state, MutationState::Deleting);
        assert!(
            app.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::NONE))
                .is_none()
        );
    }

    #[tokio::test]
    async fn calendar_delete_removes_metadata_and_uses_next_then_previous_selection() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let deleted_index = calendars
            .iter()
            .position(|calendar| calendar.id == "calendar-delete-test")
            .unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars: calendars.clone(),
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: Some(Utc::now()),
            },
        );
        app.selected_calendar = deleted_index;
        app.enter_modal(Modal::CalendarDeleteConfirm(CalendarDeleteConfirmation {
            calendar_id: "calendar-delete-test".into(),
            title: "Delete Me".into(),
        }));
        app.mutation_state = MutationState::Deleting;
        app.apply_update(WorkerUpdate::CalendarDeleteSucceeded(
            DeleteCalendarResponse {
                calendar_id: "calendar-delete-test".into(),
            },
        ));
        app.apply_update(WorkerUpdate::Snapshot(Snapshot {
            calendars: calendars
                .into_iter()
                .filter(|calendar| calendar.id != "calendar-delete-test")
                .collect(),
            events: vec![],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: Some(Utc::now()),
        }));
        assert_eq!(app.mode(), Mode::CalendarManager);
        assert!(app.calendar_delete_confirmation().is_none());
        assert!(
            app.snapshot
                .calendars
                .iter()
                .all(|calendar| calendar.id != "calendar-delete-test")
        );
        let expected_index = deleted_index.min(app.snapshot.calendars.len() - 1);
        assert_eq!(app.selected_calendar, expected_index);
    }

    #[tokio::test]
    async fn calendar_delete_prevents_read_only_calendars_and_keeps_manager_usable_after_failure() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: Some(Utc::now()),
            },
        );
        app.reset_modals_to(Modal::CalendarManager);
        app.calendar_capabilities.can_delete = true;
        app.selected_calendar = app
            .snapshot
            .calendars
            .iter()
            .position(|calendar| calendar.id == "shared")
            .unwrap();
        app.handle_key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::CalendarManager);
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("This calendar cannot be deleted")
        );

        app.enter_modal(Modal::CalendarDeleteConfirm(CalendarDeleteConfirmation {
            calendar_id: "missing-calendar".into(),
            title: "Missing".into(),
        }));
        app.mutation_state = MutationState::Deleting;
        app.apply_update(WorkerUpdate::CalendarDeleteFailed(CalendarError::NotFound));
        assert_eq!(app.mode(), Mode::CalendarManager);
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Calendar no longer exists")
        );
    }

    #[tokio::test]
    async fn a_late_calendar_reply_keeps_an_event_editor_open() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars: calendars.clone(),
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: Some(Utc::now()),
            },
        );
        app.reset_modals_to(Modal::CalendarManager);
        app.enter_modal(Modal::CalendarCreate(CalendarForm::new()));
        app.close_all_modals();
        app.begin_new_form();
        app.event_form_mut().unwrap().title = "New draft".into();

        app.apply_update(WorkerUpdate::CalendarCreateSucceeded(calendars[0].clone()));
        assert_eq!(app.mode(), Mode::Form);
        assert_eq!(app.event_form().unwrap().title, "New draft");
    }

    #[tokio::test]
    async fn a_late_calendar_reply_keeps_a_reopened_form_of_the_same_kind() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars: calendars.clone(),
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: Some(Utc::now()),
            },
        );
        app.calendar_sources = vec![CalendarSource {
            id: "source-test-1".into(),
            title: "Test Source".into(),
            source_type: "local".into(),
            is_writable: true,
        }];
        app.reset_modals_to(Modal::CalendarManager);
        app.open_calendar_create();
        app.mutation_state = MutationState::Saving;
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        app.open_calendar_create();
        app.calendar_form_mut().unwrap().title = "Second draft".into();

        app.apply_update(WorkerUpdate::CalendarCreateSucceeded(calendars[0].clone()));
        assert_eq!(app.mode(), Mode::CalendarCreate);
        assert_eq!(app.calendar_form_mut().unwrap().title, "Second draft");
    }

    #[tokio::test]
    async fn a_late_calendar_delete_failure_keeps_an_event_editor_open() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: Some(Utc::now()),
            },
        );
        app.begin_new_form();

        app.apply_update(WorkerUpdate::CalendarDeleteFailed(CalendarError::NotFound));
        assert_eq!(app.mode(), Mode::Form);
        assert_eq!(app.mutation_state, MutationState::Idle);
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Calendar no longer exists")
        );
    }
}
