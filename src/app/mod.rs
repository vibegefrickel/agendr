//! The application state: the views, the modes, the selection and the navigation. The
//! submodules add the input handlers, the editors and the background worker.

mod action;
mod alarm_editor;
mod calendar_forms;
mod clock;
mod dispatch;
mod drag;
mod event_form;
mod history;
mod keys;
mod modal;
mod move_event;
mod navigation;
mod palette;
mod quick_add;
mod recurrence_editor;
mod search;
mod selection;
mod snapshot;
mod status;
#[cfg(test)]
mod test_support;
mod timeline;
mod worker;

pub use action::UserAction;
pub use alarm_editor::{
    AlarmEditorState, AlarmValidationError, EditableAlarm, EditableAlarmData, parse_alarms,
};
pub use calendar_forms::{
    CalendarAttribute, CalendarDeleteConfirmation, CalendarForm, CalendarFormField,
    CalendarTextForm,
};
pub use clock::{Clock, ClockOffset, ClockZone};
pub use dispatch::AppCommand;
pub use drag::{DragPreview, DragSession, DragState, EventMoveTarget};
pub use event_form::{
    DeleteFlow, EditorMode, EventForm, FormField, RecurrenceMutationAction, RecurringMutation,
};
pub use history::{MutationState, ReversibleEventDraft, UndoRecord};
pub use modal::{Modal, Mode, QueryList};
pub use palette::{PaletteCommand, PaletteEntry};
pub use recurrence_editor::{
    RecurrenceEditorData, RecurrenceEditorState, RecurrenceEndMode, RecurrenceValidationError,
    WeekdayCursor, humanize_recurrence, parse_recurrence,
};
pub use search::{SearchQuery, parse_date_jump_on};
pub use status::{StatusKind, StatusLine, VisibleStatus};
pub use timeline::TimelineViewportOwner;
pub use worker::{EventMutation, MutationEffect, WorkerCommand, WorkerUpdate, spawn_worker};

use crate::{
    app::{calendar_forms::CalendarChange, history::PendingHistory, keys::KeyPrefix},
    backend::BackendState,
    config::Config,
    model::{CalendarCapabilities, CalendarInfo, CalendarSource, Snapshot},
    range::RangeRequest,
};
use chrono::{DateTime, NaiveDate, Utc};

/// The calendar view.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Day,
    Week,
    Month,
    Agenda,
}

impl View {
    /// Reads `default_view`. An unknown name gives the Week view.
    pub fn from_config(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "day" => Self::Day,
            "month" => Self::Month,
            "agenda" => Self::Agenda,
            _ => Self::Week,
        }
    }

    /// Gives the name of the view for the header and the palette.
    pub fn label(self) -> &'static str {
        match self {
            Self::Day => "Day",
            Self::Week => "Week",
            Self::Month => "Month",
            Self::Agenda => "Agenda",
        }
    }
}

/// Who owns the first rows of the Agenda viewport.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgendaAnchor {
    /// Today owns the first rows until the next navigation.
    Today,
    /// The selection owns the viewport.
    #[default]
    Selection,
}

/// The connection state that the worker reports, and whether a sync runs now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackendStatus {
    pub state: BackendState,
    pub syncing: bool,
}

/// The active date and the selected event by identity, while the view changes. An index into
/// the visible events does not survive another order or another visible range.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SelectionContext {
    active_date: NaiveDate,
    selected_event_id: Option<String>,
}

/// The occurrence that an open Details or editor overlay belongs to. A snapshot can reorder
/// the rows, and a change of a series can replace the occurrence identity, so the overlay keeps
/// the identity and not the index. The provider identity serves the lookup of a change only,
/// never the UI focus.
#[derive(Debug, Clone, PartialEq, Eq)]
struct InteractionContext {
    source_view: View,
    source_active_date: NaiveDate,
    occurrence_id: String,
    occurrence_local_date: NaiveDate,
    provider_id: Option<String>,
    calendar_id: String,
    canonical_occurrence_start: DateTime<Utc>,
}

/// The load state of the visible range. It is separate from the sync state, so that the
/// cached events stay usable while a request runs or after it fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisibleRangeState {
    Ready,
    Loading,
    Failed(VisibleRangeError),
}

/// The failed request of the visible range. The retry sends it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleRangeError {
    pub request_id: u64,
    pub range: RangeRequest,
    pub error: String,
    pub timestamp: DateTime<Utc>,
}

/// The state of the UI. The handlers change it, and the renderer only reads it.
pub struct App {
    pub config: Config,
    pub snapshot: Snapshot,
    pub active_date: NaiveDate,
    pub view: View,
    /// The open overlays, the top one last. Only the methods in `modal.rs` change it.
    modal_stack: Vec<Modal>,
    pub selected_event: usize,
    pub agenda_anchor: AgendaAnchor,
    pub selected_calendar: usize,
    pub calendar_capabilities: CalendarCapabilities,
    pub calendar_sources: Vec<CalendarSource>,
    pub sidebar_visible: bool,
    pub timeline_start_minute: u16,
    pub timeline_viewport_owner: TimelineViewportOwner,
    pub drag_session: DragSession,
    pub mutation_state: MutationState,
    pub backend: BackendStatus,
    pub should_quit: bool,
    /// The source of the current time for the keys and the renderer.
    pub clock: Clock,
    /// The last status text. Only the methods in `status.rs` write it.
    status: Option<StatusLine>,
    pub visible_range_request_id: u64,
    pub visible_range: Option<RangeRequest>,
    pub visible_range_state: VisibleRangeState,
    /// The event that the next snapshot selects, from the reply of a confirmed change.
    pending_selection: Option<String>,
    interaction_context: Option<InteractionContext>,
    next_mutation_session: u64,
    active_mutation_session: Option<u64>,
    /// The session of the change that the open editor saved. Only its reply closes the editor.
    editor_mutation_session: Option<u64>,
    /// The calendar that the next snapshot selects in the sidebar, after a calendar change.
    pending_calendar_selection: Option<String>,
    /// The first key of a two-key command, while the second key is still to come.
    pending_prefix: Option<KeyPrefix>,
    undo_stack: Vec<UndoRecord>,
    redo_stack: Vec<UndoRecord>,
    /// The largest Details scroll offset that still shows text. Only the renderer knows the
    /// wrapped height, so it reports the limit. `None` means that no limit is known yet.
    details_scroll_limit: Option<u16>,
    /// The largest Help scroll offset. The renderer reports it, as for the Details.
    help_scroll_limit: Option<u16>,
    /// The undo or redo record that the next dispatch sends to the worker.
    staged_history: Option<PendingHistory>,
    /// The records that wait for the reply of their session.
    pending_history: Vec<(u64, PendingHistory)>,
}

impl App {
    /// Starts on the current date of the system clock.
    pub fn new(config: Config, snapshot: Snapshot) -> Self {
        Self::with_clock(config, snapshot, Clock::System)
    }

    /// Starts on the date of `clock`, so that the tests and the snapshots fix the current time.
    pub fn with_clock(config: Config, snapshot: Snapshot, clock: Clock) -> Self {
        let mut app = Self::new_at(config, snapshot, clock.today());
        app.clock = clock;
        app
    }

    fn new_at(config: Config, snapshot: Snapshot, active_date: NaiveDate) -> Self {
        let view = View::from_config(&config.default_view);
        let timeline_start_minute = config.timeline.day_start_minute();
        Self {
            config,
            snapshot,
            active_date,
            view,
            modal_stack: vec![],
            selected_event: 0,
            agenda_anchor: AgendaAnchor::Selection,
            selected_calendar: 0,
            calendar_capabilities: CalendarCapabilities::default(),
            calendar_sources: vec![],
            sidebar_visible: false,
            timeline_start_minute,
            timeline_viewport_owner: TimelineViewportOwner::Auto,
            drag_session: DragSession::default(),
            mutation_state: MutationState::Idle,
            backend: BackendStatus {
                state: BackendState::Starting,
                syncing: false,
            },
            should_quit: false,
            clock: Clock::System,
            status: None,
            visible_range_request_id: 0,
            visible_range: None,
            visible_range_state: VisibleRangeState::Ready,
            pending_selection: None,
            interaction_context: None,
            next_mutation_session: 0,
            active_mutation_session: None,
            editor_mutation_session: None,
            pending_calendar_selection: None,
            pending_prefix: None,
            undo_stack: vec![],
            redo_stack: vec![],
            details_scroll_limit: None,
            help_scroll_limit: None,
            staged_history: None,
            pending_history: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn new_for_test(config: Config, snapshot: Snapshot, active_date: NaiveDate) -> Self {
        Self::new_at(config, snapshot, active_date)
    }

    /// Applies one reply of the worker. A reply of an older session or range changes only its
    /// own undo record.
    pub fn apply_update(&mut self, update: WorkerUpdate) {
        match update {
            WorkerUpdate::Syncing(value) => self.backend.syncing = value,
            WorkerUpdate::BackendState(state) => self.backend.state = state,
            WorkerUpdate::CalendarCapabilities(capabilities) => {
                self.calendar_capabilities = capabilities;
            }
            WorkerUpdate::CalendarSources(sources) => self.calendar_sources = sources,
            WorkerUpdate::Snapshot(snapshot) => self.apply_snapshot(snapshot),
            WorkerUpdate::RangeStarted(id) if id == self.visible_range_request_id => {
                self.visible_range_state = VisibleRangeState::Loading;
            }
            WorkerUpdate::RangeLoaded(id) if id == self.visible_range_request_id => {
                self.visible_range_state = VisibleRangeState::Ready;
            }
            WorkerUpdate::RangeFailed(id, error) if id == self.visible_range_request_id => {
                self.apply_visible_range_failure(id, error);
            }
            WorkerUpdate::CalendarSaving => self.mutation_state = MutationState::Saving,
            WorkerUpdate::MutationSaving { session }
                if self.mutation_session_is_current(session) =>
            {
                self.mutation_state = MutationState::Saving;
            }
            WorkerUpdate::MutationSucceeded { session, effect }
                if self.mutation_session_is_current(session) =>
            {
                self.apply_mutation_success(session, &effect);
            }
            WorkerUpdate::MutationFailed { session, error }
                if self.mutation_session_is_current(session) =>
            {
                self.apply_mutation_failure(session, error);
            }
            // The provider decided an older change. Only its own undo record follows it.
            WorkerUpdate::MutationSucceeded { session, effect } => {
                self.complete_history(session, &effect);
            }
            WorkerUpdate::MutationFailed { session, .. } => self.fail_history(session),
            WorkerUpdate::RangeStarted(_)
            | WorkerUpdate::RangeLoaded(_)
            | WorkerUpdate::RangeFailed(_, _)
            | WorkerUpdate::MutationSaving { .. } => {
                // A stale range result belongs to a range that is not visible. A stale saving
                // notice belongs to an older change and does not change the newer state.
            }
            WorkerUpdate::CalendarCreateSucceeded(calendar) => {
                self.apply_calendar_success(CalendarChange::Create, Some(calendar.id));
            }
            WorkerUpdate::CalendarRenameSucceeded(calendar) => {
                self.apply_calendar_success(CalendarChange::Rename, Some(calendar.id));
            }
            WorkerUpdate::CalendarColorSucceeded(calendar) => {
                self.apply_calendar_success(CalendarChange::Color, Some(calendar.id));
            }
            WorkerUpdate::CalendarDeleteSucceeded(_) => {
                self.apply_calendar_success(CalendarChange::Delete, None);
            }
            WorkerUpdate::CalendarCreateFailed(error) => {
                self.apply_calendar_failure(CalendarChange::Create, &error);
            }
            WorkerUpdate::CalendarRenameFailed(error) => {
                self.apply_calendar_failure(CalendarChange::Rename, &error);
            }
            WorkerUpdate::CalendarColorFailed(error) => {
                self.apply_calendar_failure(CalendarChange::Color, &error);
            }
            WorkerUpdate::CalendarDeleteFailed(error) => {
                self.apply_calendar_failure(CalendarChange::Delete, &error);
            }
            WorkerUpdate::Status(text) => self.set_notice(text),
            WorkerUpdate::Error(text) => self.set_error(text),
        }
    }

    /// Finds a calendar of the snapshot by its identity.
    pub fn calendar(&self, id: &str) -> Option<&CalendarInfo> {
        self.snapshot
            .calendars
            .iter()
            .find(|calendar| calendar.id == id)
    }
}

#[cfg(test)]
mod tests;
