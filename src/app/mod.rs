//! The application state: the zoom, the modes, the selection and the navigation. The
//! submodules add the input handlers, the editors and the background worker.

mod action;
mod alarm_editor;
mod calendar_forms;
mod clock;
mod command;
mod default_calendar;
mod dispatch;
mod drag;
mod event_form;
mod frame;
mod history;
mod insert_line;
mod keys;
mod modal;
mod move_event;
mod navigation;
mod question;
mod recurrence_editor;
mod search;
mod selection;
mod snapshot;
mod status;
#[cfg(test)]
mod test_support;
mod text_input;
mod timeline;
mod worker;
mod zoom;

pub use action::UserAction;
pub use alarm_editor::{
    AlarmEditorState, AlarmTextInput, AlarmValidationError, EditableAlarm, EditableAlarmData,
};
pub use calendar_forms::{
    CalendarAttribute, CalendarDeleteConfirmation, CalendarDetailsForm, CalendarDetailsRow,
    CalendarForm, CalendarFormField, CalendarManagerFocus, CalendarTextForm,
};
pub use clock::Clock;
pub use command::{COMMANDS, Command};
pub use dispatch::AppCommand;
pub use drag::{DragPreview, DragSession, DragState, EventMoveTarget};
pub use event_form::{
    DeleteFlow, EditorMode, EventForm, FormAccess, FormField, RecurrenceMutationAction,
    RecurringMutation,
};
pub use frame::FrameView;
#[cfg(test)]
pub(crate) use frame::{FrameWork, count_work, take_work_count};
pub use history::{MutationState, ReversibleEventDraft, UndoRecord};
pub use keys::GO_KEYS;
pub use modal::{Modal, Mode, QueryList};
pub use question::Question;
pub use recurrence_editor::{
    RecurrenceEditorData, RecurrenceEditorState, RecurrenceEndMode, RecurrenceValidationError,
    WeekdayCursor, humanize_recurrence,
};
pub use search::{SearchQuery, parse_date_jump_on};
pub use status::{StatusKind, StatusLine, VisibleStatus};
pub use text_input::EditorRequest;
pub use timeline::TimelineViewportOwner;
pub use worker::{EventMutation, MutationEffect, WorkerCommand, WorkerUpdate, spawn_worker};
pub use zoom::Zoom;

use crate::{
    app::{calendar_forms::CalendarChange, history::PendingHistory},
    backend::BackendState,
    config::Config,
    model::{CalendarCapabilities, CalendarInfo, CalendarSource, Snapshot},
    range::RangeRequest,
};
use jiff::{Timestamp, civil::Date};
use std::collections::HashMap;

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
    /// The connection state of the backend.
    pub state: BackendState,
    /// Whether a sync runs now.
    pub syncing: bool,
}

/// The occurrence that an open editor or question overlay belongs to. A snapshot can reorder
/// the rows, and a change of a series can replace the occurrence identity. The overlay
/// therefore keeps the identity and not the index. The provider identity serves the lookup of
/// a change only, never the UI focus.
#[derive(Debug, Clone, PartialEq, Eq)]
struct InteractionContext {
    source_zoom: Zoom,
    source_active_date: Date,
    occurrence_id: String,
    occurrence_local_date: Date,
    provider_id: Option<String>,
    calendar_id: String,
    canonical_occurrence_start: Timestamp,
}

/// The load state of the visible range. It is separate from the sync state. The cached events
/// stay usable while a request runs or after it fails.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisibleRangeState {
    /// The range is in the cache and no request runs.
    Ready,
    /// A request for the range runs now.
    Loading,
    /// The last request for the range failed.
    Failed(VisibleRangeError),
}

/// The failed request of the visible range. The retry sends it again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleRangeError {
    /// The identity of the failed request.
    pub request_id: u64,
    /// The range that the request asked for.
    pub range: RangeRequest,
    /// The text of the error.
    pub error: String,
    /// The time of the failure in UTC.
    pub timestamp: Timestamp,
}

/// The state of the UI. The handlers change it, and the renderer only reads it.
#[derive(Debug)]
pub struct App {
    /// The settings that the user wrote in `config.toml`.
    pub config: Config,
    /// The calendars and the events that the views show.
    pub snapshot: Snapshot,
    /// The source of the current time for the keys and the renderer.
    pub clock: Clock,
    /// The day that the views show or select.
    pub active_date: Date,
    /// The first day of the shown Fortnight. When the active date leaves the shown 14 days, the
    /// start moves. Else it stays. `None` aligns the next Fortnight to the week of the active date.
    pub(crate) fortnight_start: Option<Date>,
    /// The zoom level of the calendar view.
    pub zoom: Zoom,
    /// The width and the height of the last frame. The zoom keys read it.
    frame_size: Option<(u16, u16)>,
    /// The first minute of the day that the time grid shows at the top.
    pub timeline_start_minute: u16,
    /// Who sets the position of the time grid, the navigation or a manual scroll.
    pub timeline_viewport_owner: TimelineViewportOwner,
    /// Who owns the first rows of the Agenda.
    pub agenda_anchor: AgendaAnchor,

    /// The index of the selected event in the visible events.
    pub selected_event: usize,
    /// The index of the selected calendar in the Calendar Manager list.
    pub selected_calendar: usize,
    /// The event that the next snapshot selects, from the reply of a confirmed change.
    pending_selection: Option<String>,
    /// The calendar that the next snapshot selects in the Calendar Manager, after a calendar
    /// change. `Some(None)` selects no calendar by identity, so that the delete of the last
    /// calendar does not report it as removed.
    #[expect(
        clippy::option_option,
        reason = "the outer level tells if a change set it, the inner level gives the calendar"
    )]
    pending_calendar_selection: Option<Option<String>>,
    /// The visibility toggles that no snapshot shows yet, by calendar id. A snapshot that the
    /// worker read before the toggle then does not show the calendar again.
    pending_calendar_toggles: HashMap<String, bool>,
    interaction_context: Option<InteractionContext>,

    /// The open overlays, the top one last. Only the methods in `modal.rs` change it.
    modal_stack: Vec<Modal>,
    /// `g` waits for the second key of a go command: `t`, `d` or `c`.
    pending_go: bool,
    /// The state of the pointer drag that moves an event.
    pub drag_session: DragSession,
    /// The largest Help scroll offset that still shows text. Only the renderer knows the
    /// height of the text, so it reports the limit. `None` means that no limit is known yet.
    help_scroll_limit: Option<u16>,
    /// The largest scroll offset of the read-only form. The renderer reports it, as for the
    /// Help.
    form_scroll_limit: Option<u16>,
    /// Whether the event loop must end the session.
    pub should_quit: bool,
    /// The text that the event loop opens in the external editor. Only `Ctrl-G` sets it.
    editor_request: Option<EditorRequest>,

    /// The connection state of the backend and the sync flag.
    pub backend: BackendStatus,
    /// The calendar changes that the backend allows.
    pub calendar_capabilities: CalendarCapabilities,
    /// The sources of the calendars, for example iCloud or a local account.
    pub calendar_sources: Vec<CalendarSource>,
    /// The number of the latest request for the visible range.
    pub visible_range_request_id: u64,
    /// The range that the latest request asked for.
    pub visible_range: Option<RangeRequest>,
    /// Whether the visible range loads, is ready or failed.
    pub visible_range_state: VisibleRangeState,
    /// The last status text. Only the methods in `status.rs` write it.
    status: Option<StatusLine>,

    /// The state of the last change of an event or a calendar.
    pub mutation_state: MutationState,
    next_mutation_session: u64,
    active_mutation_session: Option<u64>,
    /// The error of an older event change. The success notice of a newer change keeps it.
    stale_mutation_error: Option<StatusLine>,
    /// The session of the change that the open editor saved. Only its reply closes the editor.
    editor_mutation_session: Option<u64>,
    undo_stack: Vec<UndoRecord>,
    redo_stack: Vec<UndoRecord>,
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

    fn new_at(config: Config, snapshot: Snapshot, active_date: Date) -> Self {
        let timeline_start_minute = config.timeline.day_start_minute();
        Self {
            config,
            snapshot,
            clock: Clock::System,
            active_date,
            fortnight_start: None,
            zoom: Zoom::Days(7),
            frame_size: None,
            timeline_start_minute,
            timeline_viewport_owner: TimelineViewportOwner::Auto,
            agenda_anchor: AgendaAnchor::Selection,
            selected_event: 0,
            selected_calendar: 0,
            pending_selection: None,
            pending_calendar_selection: None,
            pending_calendar_toggles: HashMap::new(),
            interaction_context: None,
            modal_stack: vec![],
            pending_go: false,
            drag_session: DragSession::default(),
            help_scroll_limit: None,
            form_scroll_limit: None,
            should_quit: false,
            editor_request: None,
            backend: BackendStatus {
                state: BackendState::Starting,
                syncing: false,
            },
            calendar_capabilities: CalendarCapabilities::default(),
            calendar_sources: vec![],
            visible_range_request_id: 0,
            visible_range: None,
            visible_range_state: VisibleRangeState::Ready,
            status: None,
            mutation_state: MutationState::Idle,
            next_mutation_session: 0,
            active_mutation_session: None,
            stale_mutation_error: None,
            editor_mutation_session: None,
            undo_stack: vec![],
            redo_stack: vec![],
            staged_history: None,
            pending_history: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn new_for_test(config: Config, snapshot: Snapshot, active_date: Date) -> Self {
        Self::new_at(config, snapshot, active_date)
    }

    /// Applies one reply of the worker. A reply of an older session or range changes only its
    /// own undo record.
    pub fn apply_update(&mut self, update: WorkerUpdate) {
        match update {
            WorkerUpdate::Syncing(value) => self.backend.syncing = value,
            // The status bar reads the time of the last refresh from the snapshot.
            WorkerUpdate::Synced => {
                self.snapshot.updated_at = Some(self.clock.zoned_now().timestamp());
            }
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
            WorkerUpdate::MutationSaving { session } => self.apply_mutation_saving(session),
            WorkerUpdate::MutationSucceeded { session, effect } => {
                self.apply_mutation_success(session, &effect);
            }
            WorkerUpdate::MutationFailed { session, error } => {
                self.apply_mutation_failure(session, error);
            }
            // A stale range result belongs to a range that is not visible.
            WorkerUpdate::RangeStarted(_)
            | WorkerUpdate::RangeLoaded(_)
            | WorkerUpdate::RangeFailed(_, _) => {}
            WorkerUpdate::CalendarCreateSucceeded(calendar) => {
                self.apply_calendar_success(CalendarChange::Create, Some(calendar.id));
            }
            WorkerUpdate::CalendarRenameSucceeded(calendar) => {
                self.apply_calendar_details_success(CalendarChange::Rename, &calendar);
            }
            WorkerUpdate::CalendarColorSucceeded(calendar) => {
                self.apply_calendar_details_success(CalendarChange::Color, &calendar);
            }
            WorkerUpdate::CalendarDeleteSucceeded(_) => {
                self.apply_calendar_success(CalendarChange::Delete, None);
            }
            WorkerUpdate::CalendarCreateFailed(error) => {
                self.apply_calendar_failure(CalendarChange::Create, &error);
            }
            WorkerUpdate::CalendarRenameFailed(error) => {
                self.apply_calendar_details_failure(CalendarChange::Rename, &error);
            }
            WorkerUpdate::CalendarColorFailed(error) => {
                self.apply_calendar_details_failure(CalendarChange::Color, &error);
            }
            WorkerUpdate::CalendarDeleteFailed(error) => {
                self.apply_calendar_failure(CalendarChange::Delete, &error);
            }
            WorkerUpdate::Status(text) => self.set_notice(text),
            WorkerUpdate::Error(text) => {
                // After a confirmed change, an error before the next snapshot means that the
                // refresh failed. No snapshot takes the pending selection then, and key moves
                // wait for it.
                self.pending_selection = None;
                self.set_error(text);
            }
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
