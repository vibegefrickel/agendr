//! The application state: the views, the modes, the selection and the navigation. The
//! submodules add the input handlers, the editors and the background worker.

mod alarm_editor;
mod calendar_forms;
mod dispatch;
mod drag;
mod event_form;
mod history;
mod keys;
mod modal;
mod palette;
mod quick_add;
mod recurrence_editor;
mod search;
mod status;
#[cfg(test)]
mod test_support;
mod timeline;
mod worker;

pub use alarm_editor::{
    AlarmEditorState, AlarmValidationError, EditableAlarm, EditableAlarmData, parse_alarms,
};
pub use calendar_forms::{
    CalendarAttribute, CalendarDeleteConfirmation, CalendarForm, CalendarFormField,
    CalendarTextForm,
};
pub use dispatch::AppCommand;
pub use drag::{DragPreview, DragSession, DragState, EventMoveTarget};
pub use event_form::{
    DeleteFlow, EditorMode, EventForm, FormField, RecurrenceMutationAction, RecurringMutation,
};
pub use history::{MutationState, ReversibleEventDraft, UndoRecord};
pub use keys::UserAction;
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
    app::{
        calendar_forms::CalendarChange, history::PendingHistory, keys::KeyPrefix,
        search::local_midnight,
    },
    backend::BackendState,
    config::Config,
    model::{
        CalendarCapabilities, CalendarDateRange, CalendarInfo, CalendarSource, Event, Snapshot,
    },
    range::{RangePriority, RangeReason, RangeRequest},
};
use chrono::{DateTime, Datelike, Duration, Local, Months, NaiveDate, Utc};
use std::time::Instant;

/// The time source of the app. A fixed instant makes renders and tests independent of the wall clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Clock {
    /// The system clock.
    #[default]
    System,
    /// One fixed instant that never moves.
    Fixed(DateTime<Local>),
}

impl Clock {
    /// Gives the current local time, so every reader of the time uses the same source.
    pub fn now(self) -> DateTime<Local> {
        match self {
            Self::System => Local::now(),
            Self::Fixed(instant) => instant,
        }
    }

    /// Gives the current local date, so the today marker and the today keys agree.
    pub fn today(self) -> NaiveDate {
        self.now().date_naive()
    }

    /// Gives a monotonic mark on the system clock only, so that a wall clock jump cannot
    /// extend a timeout and a fixed clock stays deterministic.
    pub fn monotonic(self) -> Option<Instant> {
        match self {
            Self::System => Some(Instant::now()),
            Self::Fixed(_) => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum View {
    Day,
    Week,
    Month,
    Agenda,
}

impl View {
    pub fn from_config(value: &str) -> Self {
        match value.to_ascii_lowercase().as_str() {
            "day" => Self::Day,
            "month" => Self::Month,
            "agenda" => Self::Agenda,
            _ => Self::Week,
        }
    }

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
    /// Today owns Agenda's first viewport until the next explicit navigation.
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

/// A short-lived, stable-ID snapshot of the current interaction context.
/// `selected_event` remains the sole stored UI selection index; this context
/// exists only while moving between views or replacing a snapshot, where an
/// index cannot safely survive a different ordering or visibility window.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SelectionContext {
    active_date: NaiveDate,
    selected_event_id: Option<String>,
}

/// The stable occurrence that owns a short-lived Details/editor workflow.
///
/// `selected_event` is intentionally still the application's only stored
/// selection index. This anchor is needed only while a modal is open: a
/// snapshot can reorder visible rows, and recurring `EventKit` mutations can
/// replace the concrete occurrence identity. Provider identity remains here
/// solely as canonical mutation lookup data; it is never used as UI focus.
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

/// State for the interval currently represented by the calendar view. This is
/// deliberately independent from global synchronization: cached events remain
/// usable while an `EventKit` request is in flight or has failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VisibleRangeState {
    Ready,
    Loading,
    Failed(VisibleRangeError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VisibleRangeError {
    pub request_id: u64,
    pub range: RangeRequest,
    pub error: String,
    pub timestamp: DateTime<Utc>,
}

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
    pending_selection: Option<String>,
    interaction_context: Option<InteractionContext>,
    next_mutation_session: u64,
    active_mutation_session: Option<u64>,
    pending_calendar_selection: Option<String>,
    /// The first key of a two-key command, while the second key is still to come.
    pending_prefix: Option<KeyPrefix>,
    undo_stack: Vec<UndoRecord>,
    redo_stack: Vec<UndoRecord>,
    pending_history: Option<PendingHistory>,
}

impl App {
    pub fn new(config: Config, snapshot: Snapshot) -> Self {
        Self::with_clock(config, snapshot, Clock::System)
    }

    /// Starts on the date of `clock`, so tests and snapshots can fix the current time.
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
            pending_calendar_selection: None,
            pending_prefix: None,
            undo_stack: vec![],
            redo_stack: vec![],
            pending_history: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn new_for_test(config: Config, snapshot: Snapshot, active_date: NaiveDate) -> Self {
        Self::new_at(config, snapshot, active_date)
    }

    /// Keeps `apply_update` short; a snapshot swap must carry selection and form targets across.
    fn apply_snapshot(&mut self, snapshot: Snapshot) {
        let details_target_id = self
            .interaction_context
            .as_ref()
            .filter(|_| {
                self.modal_stack
                    .iter()
                    .any(|modal| matches!(modal, Modal::Details { .. }))
            })
            .map(|context| context.occurrence_id.clone())
            .or_else(|| {
                (self.mode() == Mode::Details)
                    .then(|| self.selected_event_ref().map(|event| event.id.clone()))
                    .flatten()
            });
        let selected_id = self
            .pending_selection
            .take()
            .or_else(|| {
                self.interaction_context
                    .as_ref()
                    .map(|context| context.occurrence_id.clone())
            })
            .or_else(|| self.selected_event_ref().map(|event| event.id.clone()));
        let selected_calendar_id = self.pending_calendar_selection.take().or_else(|| {
            self.snapshot
                .calendars
                .get(self.selected_calendar)
                .map(|calendar| calendar.id.clone())
        });
        let form_calendar_id = self.event_form().and_then(|form| {
            self.snapshot
                .calendars
                .get(form.calendar_index)
                .map(|calendar| calendar.id.clone())
        });
        self.snapshot = snapshot;
        if let Some(id) = form_calendar_id {
            let index = self
                .snapshot
                .calendars
                .iter()
                .position(|calendar| calendar.id == id);
            // Keep the draft intact but make its destination
            // invalid so a later save cannot silently target a
            // different calendar after external deletion.
            let calendar_count = self.snapshot.calendars.len();
            if let Some(form) = self.event_form_mut() {
                form.calendar_index = index.unwrap_or(calendar_count);
            }
            if index.is_none() {
                self.set_error("The draft calendar was removed; choose another calendar");
            }
        }
        if let Some(id) = selected_calendar_id {
            if let Some(index) = self
                .snapshot
                .calendars
                .iter()
                .position(|calendar| calendar.id == id)
            {
                self.selected_calendar = index;
            } else {
                self.selected_calendar = self
                    .selected_calendar
                    .min(self.snapshot.calendars.len().saturating_sub(1));
                if matches!(
                    self.mode(),
                    Mode::CalendarManager | Mode::CalendarManagerDetails
                ) {
                    self.set_notice("Selected calendar was removed");
                }
            }
        } else {
            self.selected_calendar = self
                .selected_calendar
                .min(self.snapshot.calendars.len().saturating_sub(1));
        }
        if let Some(id) = selected_id {
            if !self.select_visible_event_id(&id) {
                self.clear_event_selection();
                self.set_notice("Selected event was removed");
            }
        } else {
            self.clamp_selection();
        }
        // Details are a view of one stable event identity. If an
        // authoritative refresh removed that identity, close instead
        // of reusing the fallback row and showing another event as if
        // it were the original details target.
        if let Some(id) = details_target_id
            && !self.visible_events().iter().any(|event| event.id == id)
        {
            self.close_all_modals();
            self.interaction_context = None;
        }
    }

    /// Keeps `apply_update` short; a failed visible range needs a fallback request to report.
    fn apply_visible_range_failure(&mut self, id: u64, error: String) {
        let range = self.visible_range.unwrap_or_else(|| RangeRequest {
            id,
            start: self.view_range().0,
            end: self.view_range().1,
            all_day_range: {
                let (start_date, end_date_exclusive) = self.view_date_range();
                Some(CalendarDateRange {
                    start_date,
                    end_date_exclusive,
                })
            },
            reason: RangeReason::VisibleWeek,
            priority: RangePriority::Interactive,
        });
        self.visible_range_state = VisibleRangeState::Failed(VisibleRangeError {
            request_id: id,
            range,
            error: error.clone(),
            timestamp: Utc::now(),
        });
        self.set_error(error);
    }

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
                self.apply_mutation_success(&effect);
            }
            WorkerUpdate::MutationFailed { session, error }
                if self.mutation_session_is_current(session) =>
            {
                self.apply_mutation_failure(error);
            }
            WorkerUpdate::RangeStarted(_)
            | WorkerUpdate::RangeLoaded(_)
            | WorkerUpdate::RangeFailed(_, _)
            | WorkerUpdate::MutationSaving { .. }
            | WorkerUpdate::MutationSucceeded { .. }
            | WorkerUpdate::MutationFailed { .. } => {
                // A stale range result belongs to a range that is no longer visible.
                // A previous request completed after its editor was cancelled
                // or replaced. Its provider result is still reconciled by the
                // worker, but it cannot mutate this newer UI session.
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

    pub fn visible_events(&self) -> Vec<&Event> {
        let (start, end) = self.view_range();
        let (visible_start_date, visible_end_date) = self.view_date_range();
        let enabled = self
            .snapshot
            .calendars
            .iter()
            .filter(|c| c.enabled)
            .map(|c| c.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        let mut events = self
            .snapshot
            .events
            .iter()
            .filter(|event| {
                let intersects = if event.all_day_date_range().is_some() {
                    event.all_day_intersects_dates(visible_start_date, visible_end_date)
                } else {
                    event.start < end && event.end > start
                };
                intersects && enabled.contains(event.calendar_id.as_str())
            })
            .collect::<Vec<_>>();
        events.sort_by_key(|e| (e.start, e.end));
        events
    }

    pub fn selected_event_ref(&self) -> Option<&Event> {
        match self.modal() {
            Some(Modal::Search(search)) => self
                .search_results_for(&search.query)
                .get(search.selected)
                .copied(),
            _ => self
                .visible_events()
                .get(self.selected_event)
                .copied()
                // Month actions must target an event from the active calendar
                // date, never a stale selection carried from another cell.
                .filter(|event| {
                    !matches!(self.view, View::Month) || event.occurs_on(self.active_date)
                }),
        }
    }

    /// Details are anchored to an explicit occurrence rather than whichever
    /// visible row currently occupies `selected_event`. This matters while a
    /// refresh reorders rows and for Month events represented behind overflow.
    pub fn details_event_ref(&self) -> Option<&Event> {
        let context = self.interaction_context.as_ref()?;
        self.visible_events()
            .into_iter()
            .find(|event| event.id == context.occurrence_id)
    }

    fn selection_context(&self) -> SelectionContext {
        let selected = self.selected_event_ref();
        SelectionContext {
            active_date: self.active_date,
            selected_event_id: selected.map(|event| event.id.clone()),
        }
    }

    fn select_visible_event_id(&mut self, id: &str) -> bool {
        let Some(index) = self
            .visible_events()
            .iter()
            .position(|event| event.id == id)
        else {
            return false;
        };
        self.selected_event = index;
        true
    }

    fn clear_event_selection(&mut self) {
        // `usize::MAX` is an intentionally out-of-range index. Keeping the
        // existing index field avoids a parallel selection state while making
        // `selected_event_ref()` reliably return None rather than a neighbour.
        self.selected_event = usize::MAX;
    }

    fn restore_selection_context(&mut self, context: SelectionContext) {
        // Calendar navigation and event focus are independent. A multi-day
        // occurrence can be focused while its original start date is weeks
        // earlier than the date currently being viewed; restoring that focus
        // must never move Month or Agenda back to the occurrence's start.
        self.active_date = context.active_date;
        if let Some(id) = context.selected_event_id {
            if !self.select_visible_event_id(&id) {
                self.clear_event_selection();
            }
        } else {
            self.clear_event_selection();
        }
    }

    pub fn calendar(&self, id: &str) -> Option<&CalendarInfo> {
        self.snapshot
            .calendars
            .iter()
            .find(|calendar| calendar.id == id)
    }

    pub fn view_range(&self) -> (DateTime<Utc>, DateTime<Utc>) {
        let (start_date, end_date) = self.view_date_range();
        (local_midnight(start_date), local_midnight(end_date))
    }

    fn view_date_range(&self) -> (NaiveDate, NaiveDate) {
        match self.view {
            View::Day => (self.active_date, self.active_date + Duration::days(1)),
            // A week is a rolling seven-day window anchored at the active
            // calendar date. This keeps one-day navigation visibly in sync
            // with both rendering and the EnsureRange request; H/L still
            // moves the same window by a full seven-day period.
            View::Week => (self.active_date, self.active_date + Duration::days(7)),
            View::Month => {
                let first = self.active_date - Duration::days(self.active_date.day0().into());
                let offset = if self.config.week_start.eq_ignore_ascii_case("sunday") {
                    first.weekday().num_days_from_sunday()
                } else {
                    first.weekday().num_days_from_monday()
                };
                let start = first - Duration::days(offset.into());
                (start, start + Duration::days(42))
            }
            View::Agenda => (self.active_date, self.active_date + Duration::days(60)),
        }
    }

    pub fn visible_range_request(&mut self) -> RangeRequest {
        let (start, end) = self.view_range();
        let (start_date, end_date_exclusive) = self.view_date_range();
        self.visible_range_request_id = self.visible_range_request_id.wrapping_add(1).max(1);
        let request = RangeRequest {
            id: self.visible_range_request_id,
            start,
            end,
            all_day_range: Some(CalendarDateRange {
                start_date,
                end_date_exclusive,
            }),
            reason: match self.view {
                View::Day => RangeReason::VisibleDay,
                View::Week => RangeReason::VisibleWeek,
                View::Month => RangeReason::VisibleMonth,
                View::Agenda => RangeReason::AgendaPage,
            },
            priority: RangePriority::Interactive,
        };
        self.visible_range = Some(request);
        self.visible_range_state = VisibleRangeState::Loading;
        request
    }

    fn move_selection(&mut self, delta: isize) {
        self.agenda_anchor = AgendaAnchor::Selection;
        let count = self.visible_events().len();
        if count == 0 {
            self.clear_event_selection();
        } else if self.selected_event >= count {
            self.selected_event = if delta < 0 { count - 1 } else { 0 };
        } else if delta < 0 {
            self.selected_event = self.selected_event.saturating_sub(delta.unsigned_abs());
        } else {
            self.selected_event = (self.selected_event + delta as usize).min(count - 1);
        }
    }

    /// Gives the Month cell and the Tab selection one order: multi-day, all-day, then timed.
    pub(crate) fn month_cell_events(&self, date: NaiveDate) -> Vec<&Event> {
        let mut events = self
            .snapshot
            .events
            .iter()
            .filter(|event| {
                self.calendar(&event.calendar_id)
                    .is_some_and(|calendar| calendar.enabled)
                    && event.occurs_on(date)
            })
            .collect::<Vec<_>>();
        events.sort_by(|left, right| {
            let kind = |event: &&Event| {
                let multi_day = event
                    .all_day_date_range()
                    .is_some_and(|(start, end)| end > start + Duration::days(1))
                    || (!event.all_day
                        && event.start.with_timezone(&Local).date_naive()
                            != event.end.with_timezone(&Local).date_naive());
                match (multi_day, event.all_day) {
                    (true, _) => 0,
                    (false, true) => 1,
                    (false, false) => 2,
                }
            };
            kind(left)
                .cmp(&kind(right))
                .then_with(|| left.start.cmp(&right.start))
                .then_with(|| left.id.cmp(&right.id))
        });
        events
    }

    fn move_month_event_selection(&mut self, delta: isize) {
        let visible = self.visible_events();
        // Tab walks the active cell in display order. The selection stays an index into
        // `visible_events()`, so Tab skips a cell event outside the visible range.
        let indices = self
            .month_cell_events(self.active_date)
            .into_iter()
            .filter_map(|event| {
                visible
                    .iter()
                    .position(|candidate| std::ptr::eq(*candidate, event))
            })
            .collect::<Vec<_>>();
        let Some(first) = indices.first().copied() else {
            self.clear_event_selection();
            self.set_notice("No events on the active date");
            return;
        };
        let current = indices
            .iter()
            .position(|index| *index == self.selected_event);
        let selected = match current {
            Some(current) => {
                let count = isize::try_from(indices.len()).unwrap_or(isize::MAX);
                let current = isize::try_from(current).unwrap_or(isize::MAX);
                let next = usize::try_from(current.saturating_add(delta).rem_euclid(count))
                    .unwrap_or_default();
                indices[next]
            }
            None if delta < 0 => *indices.last().unwrap_or(&first),
            None => first,
        };
        self.selected_event = selected;
    }

    fn navigate_date(&mut self, direction: i32) {
        self.agenda_anchor = AgendaAnchor::Selection;
        self.active_date += Duration::days(i64::from(direction));
        self.clear_event_selection();
        self.reset_timeline_viewport_if_needed();
    }

    fn navigate_period(&mut self, direction: i32) {
        self.agenda_anchor = AgendaAnchor::Selection;
        self.active_date = match self.view {
            View::Month if direction < 0 => self
                .active_date
                .checked_sub_months(Months::new(1))
                .unwrap_or(self.active_date),
            View::Month => self
                .active_date
                .checked_add_months(Months::new(1))
                .unwrap_or(self.active_date),
            View::Week => self.active_date + Duration::days(7 * i64::from(direction)),
            _ => self.active_date + Duration::days(i64::from(direction)),
        };
        self.clear_event_selection();
        self.reset_timeline_viewport_if_needed();
    }

    fn set_view(&mut self, view: View) {
        self.agenda_anchor = AgendaAnchor::Selection;
        let context = self.selection_context();
        self.view = view;
        self.restore_selection_context(context);
    }

    pub(crate) fn go_to_today_at(&mut self, today: NaiveDate) -> WorkerCommand {
        let mut context = self.selection_context();
        context.active_date = today;
        self.active_date = today;
        self.restore_selection_context(context);
        self.agenda_anchor = if self.view == View::Agenda {
            AgendaAnchor::Today
        } else {
            AgendaAnchor::Selection
        };
        if self.agenda_anchor == AgendaAnchor::Today
            && self
                .selected_event_ref()
                .is_some_and(|event| !event.occurs_on(today))
        {
            self.clear_event_selection();
        }
        self.reset_timeline_viewport_if_needed();
        self.close_all_modals();
        WorkerCommand::EnsureRange(self.visible_range_request())
    }

    pub(crate) fn reanchor_agenda_selection(&mut self, selected_row: Option<usize>, rows: u16) {
        if self.agenda_anchor == AgendaAnchor::Today
            && selected_row.is_some_and(|row| row >= usize::from(rows))
        {
            self.clear_event_selection();
        }
    }

    fn clamp_selection(&mut self) {
        if self.selected_event < self.visible_events().len() {
            return;
        }
        self.clear_event_selection();
    }
}

#[cfg(test)]
mod tests;
