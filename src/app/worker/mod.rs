//! The background worker. It talks to the backend and the cache and sends `WorkerUpdate`
//! values to the UI.

mod calendar;
mod event_change;
mod open_url;
mod sync;

use crate::{
    app::Clock,
    backend::{BackendState, CalendarBackend},
    cache::{Cache, DateRange},
    channel::SendOrDrop as _,
    model::{
        AlarmMutation, CalendarCapabilities, CalendarError, CalendarInfo, CalendarSource,
        CreateCalendarRequest, DeleteCalendarRequest, DeleteCalendarResponse, EventDraft,
        EventSpan, EventTimeMutation, RecurrenceMutationScope, RenameCalendarRequest,
        SetCalendarColorRequest, Snapshot,
    },
    range::RangeRequest,
};
use chrono::{DateTime, Duration, Utc};
use std::sync::Arc;
use sync::{OutsideCoverage, load_visible_range, synchronize};
use tokio::sync::mpsc;

/// One event change from the UI. `App::dispatch` gives it a session, and the worker tags each
/// reply with that session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventMutation {
    /// Adds a new event.
    Create { event: EventDraft },
    /// Changes an existing event or a part of its series.
    Update {
        event: EventDraft,
        span: EventSpan,
        recurrence_scope: Option<RecurrenceMutationScope>,
        alarms: AlarmMutation,
        time_mutation: EventTimeMutation,
    },
    /// Removes an event or a part of its series.
    Delete {
        event_id: String,
        span: EventSpan,
        recurrence_scope: Option<RecurrenceMutationScope>,
    },
}

/// A request from the UI to the worker.
#[derive(Debug)]
pub enum WorkerCommand {
    Refresh,
    RefreshRange(RangeRequest),
    SetCalendarEnabled(String, bool),
    CreateCalendar(CreateCalendarRequest),
    RenameCalendar(RenameCalendarRequest),
    SetCalendarColor(SetCalendarColorRequest),
    DeleteCalendar(DeleteCalendarRequest),
    /// An event change and its session. The worker tags each reply with the session.
    /// The `Box` keeps the command small, because the other variants are few bytes.
    MutateEvent {
        session: u64,
        mutation: Box<EventMutation>,
    },
    OpenUrl(String),
    EnsureRange(RangeRequest),
}

/// A result or a state change that the worker sends to the UI.
#[derive(Debug)]
pub enum WorkerUpdate {
    Syncing(bool),
    BackendState(BackendState),
    Snapshot(Snapshot),
    CalendarCapabilities(CalendarCapabilities),
    CalendarSources(Vec<CalendarSource>),
    CalendarCreateSucceeded(CalendarInfo),
    CalendarCreateFailed(CalendarError),
    CalendarRenameSucceeded(CalendarInfo),
    CalendarRenameFailed(CalendarError),
    CalendarColorSucceeded(CalendarInfo),
    CalendarColorFailed(CalendarError),
    CalendarDeleteSucceeded(DeleteCalendarResponse),
    CalendarDeleteFailed(CalendarError),
    RangeStarted(u64),
    RangeLoaded(u64),
    RangeFailed(u64, String),
    /// A calendar create, rename or color change started. Calendar changes have no session.
    CalendarSaving,
    /// The worker started the event change of `session`.
    MutationSaving {
        session: u64,
    },
    /// The provider accepted the event change of `session`.
    MutationSucceeded {
        session: u64,
        effect: MutationEffect,
    },
    /// The event change of `session` failed. `error` is the text for the status line.
    MutationFailed {
        session: u64,
        error: String,
    },
    Status(String),
    Error(String),
}

/// What a confirmed event change did. The UI reads the selection, the status and the undo
/// record from it, and the worker reads the ranges to refresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MutationEffect {
    Created {
        event_id: String,
        interval: (DateTime<Utc>, DateTime<Utc>),
    },
    Updated {
        event_id: String,
        before_interval: (DateTime<Utc>, DateTime<Utc>),
        after_interval: (DateTime<Utc>, DateTime<Utc>),
        recurrence_scope: Option<RecurrenceMutationScope>,
    },
    Deleted {
        event_id: String,
        interval: (DateTime<Utc>, DateTime<Utc>),
        recurrence_scope: Option<RecurrenceMutationScope>,
    },
}

impl MutationEffect {
    /// Gives the event that the UI selects after the change.
    pub(super) fn event_id(&self) -> &str {
        match self {
            Self::Created { event_id, .. }
            | Self::Updated { event_id, .. }
            | Self::Deleted { event_id, .. } => event_id,
        }
    }

    /// Gives the status text of the change.
    pub(super) fn label(&self) -> &'static str {
        match self {
            Self::Created { .. } => "Event created",
            Self::Updated { .. } => "Event updated",
            Self::Deleted { .. } => "Event deleted",
        }
    }
}

/// Starts the background worker. `clock` gives the center of the cache window, so that the
/// worker and the UI agree on the current time.
pub fn spawn_worker(
    backend: Arc<dyn CalendarBackend>,
    cache: Cache,
    clock: Clock,
    refresh_seconds: u64,
    cache_past_days: u32,
    cache_future_days: u32,
) -> (
    mpsc::UnboundedSender<WorkerCommand>,
    mpsc::UnboundedReceiver<WorkerUpdate>,
) {
    let (commands_tx, mut commands_rx) = mpsc::unbounded_channel();
    let (updates_tx, updates_rx) = mpsc::unbounded_channel();
    let worker = WorkerTask {
        backend,
        cache,
        updates: updates_tx,
        clock,
        cache_past_days,
        cache_future_days,
    };
    tokio::spawn(async move {
        let mut changes = worker.backend.subscribe_changes();
        let mut backend_states = worker.backend.subscribe_backend_state();
        let refresh_period = std::time::Duration::from_secs(refresh_seconds.max(5));
        // The first synchronize below refreshes the window. The periodic tick starts one period
        // later, so that it does not repeat the startup work or race a store change in a test.
        let mut interval =
            tokio::time::interval_at(tokio::time::Instant::now() + refresh_period, refresh_period);
        let mut pending_change_refresh = None::<tokio::time::Instant>;
        worker.synchronize(OutsideCoverage::Forget).await;
        loop {
            tokio::select! {
                Some(command) = commands_rx.recv() => worker.handle_command(command).await,
                _ = changes.recv() => {
                    // EventKit sends one store-wide notification without the changed event or
                    // calendar. The refresh overrides the fetched coverage, because
                    // `EnsureRange` treats a stale complete range as loaded.
                    tracing::debug!(
                        changed_identity = "unavailable",
                        refresh = "scheduled",
                        delay_ms = 750,
                        coverage = "overridden",
                        "cache eventkit_change received"
                    );
                    // EventKit often sends a burst of notifications for one edit. The deadline
                    // merges the burst and does not delay the input or an explicit refresh.
                    pending_change_refresh = Some(tokio::time::Instant::now() + std::time::Duration::from_millis(750));
                }
                Ok(state) = backend_states.recv() => {
                    worker.updates.send_or_drop(WorkerUpdate::BackendState(state));
                }
                () = async {
                    match pending_change_refresh {
                        Some(deadline) => tokio::time::sleep_until(deadline).await,
                        None => std::future::pending::<()>().await,
                    }
                } => {
                    pending_change_refresh = None;
                    tracing::debug!(refresh = "started", scope = "cache-window", "cache eventkit_change");
                    worker.synchronize(OutsideCoverage::Refetch).await;
                }
                _ = interval.tick() => worker.synchronize(OutsideCoverage::Keep).await,
                else => break,
            }
        }
    });
    (commands_tx, updates_rx)
}

/// A half-open `[start, end)` event interval in UTC.
type Interval = (DateTime<Utc>, DateTime<Utc>);

/// The state of the worker task. Each command handler is a short method on it.
struct WorkerTask {
    backend: Arc<dyn CalendarBackend>,
    cache: Cache,
    updates: mpsc::UnboundedSender<WorkerUpdate>,
    clock: Clock,
    cache_past_days: u32,
    cache_future_days: u32,
}

impl WorkerTask {
    /// Refreshes the cache window around the current time. The loop and the commands share it.
    async fn synchronize(&self, outside: OutsideCoverage) {
        let now = self.now();
        let window = DateRange {
            start: now - Duration::days(i64::from(self.cache_past_days)),
            end: now + Duration::days(i64::from(self.cache_future_days)),
        };
        synchronize(&self.backend, &self.cache, &self.updates, window, outside).await;
    }

    /// Reads the current instant from the app clock, so that a fixed clock controls the worker.
    fn now(&self) -> DateTime<Utc> {
        self.clock.zoned_now().with_timezone(&Utc)
    }

    /// Routes one UI command to its handler.
    async fn handle_command(&self, command: WorkerCommand) {
        match command {
            WorkerCommand::Refresh => self.synchronize(OutsideCoverage::Refetch).await,
            WorkerCommand::EnsureRange(request) => {
                load_visible_range(&self.backend, &self.cache, &self.updates, request, false).await;
            }
            WorkerCommand::RefreshRange(request) => {
                load_visible_range(&self.backend, &self.cache, &self.updates, request, true).await;
            }
            WorkerCommand::SetCalendarEnabled(id, enabled) => {
                self.set_calendar_enabled(&id, enabled);
            }
            WorkerCommand::CreateCalendar(request) => {
                self.updates.send_or_drop(WorkerUpdate::CalendarSaving);
                let change = self.backend.create_calendar(request);
                self.run_calendar_change(
                    change,
                    WorkerUpdate::CalendarCreateSucceeded,
                    WorkerUpdate::CalendarCreateFailed,
                    "Calendar created",
                )
                .await;
            }
            WorkerCommand::RenameCalendar(request) => {
                self.updates.send_or_drop(WorkerUpdate::CalendarSaving);
                let change = self.backend.rename_calendar(request);
                self.run_calendar_change(
                    change,
                    WorkerUpdate::CalendarRenameSucceeded,
                    WorkerUpdate::CalendarRenameFailed,
                    "Calendar renamed",
                )
                .await;
            }
            WorkerCommand::SetCalendarColor(request) => {
                self.updates.send_or_drop(WorkerUpdate::CalendarSaving);
                let change = self.backend.set_calendar_color(request);
                self.run_calendar_change(
                    change,
                    WorkerUpdate::CalendarColorSucceeded,
                    WorkerUpdate::CalendarColorFailed,
                    "Calendar color changed",
                )
                .await;
            }
            // The UI sets the deleting state itself. A saving state from here replaces it, so the
            // delete sends none.
            WorkerCommand::DeleteCalendar(request) => {
                let change = self.backend.delete_calendar(request);
                self.run_calendar_change(
                    change,
                    WorkerUpdate::CalendarDeleteSucceeded,
                    WorkerUpdate::CalendarDeleteFailed,
                    "Calendar deleted",
                )
                .await;
            }
            WorkerCommand::MutateEvent { session, mutation } => {
                self.mutate_event(session, *mutation).await;
            }
            WorkerCommand::OpenUrl(url) => self.open_url(&url).await,
        }
    }
}

#[cfg(test)]
mod tests;
