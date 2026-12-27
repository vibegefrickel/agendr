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
use jiff::{SignedDuration, Timestamp};
use std::sync::{Arc, Mutex, PoisonError};
use sync::{OutsideCoverage, load_visible_range, synchronize};
use tokio::{sync::mpsc, task::JoinHandle};

/// One event change from the UI. `App::dispatch` gives it a session, and the worker tags each
/// reply with that session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventMutation {
    /// Adds a new event.
    Create {
        /// The draft of the new event.
        event: EventDraft,
    },
    /// Changes an existing event or a part of its series.
    Update {
        /// The draft with the changed fields.
        event: EventDraft,
        /// Tells whether the change covers one event or the following events of a series.
        span: EventSpan,
        /// The part of a recurring series that the change covers.
        recurrence_scope: Option<RecurrenceMutationScope>,
        /// The change to the alarms of the event.
        alarms: AlarmMutation,
        /// Tells how the update writes the time of the event.
        time_mutation: EventTimeMutation,
    },
    /// Removes an event or a part of its series.
    Delete {
        /// The event id that `EventKit` assigns.
        event_id: String,
        /// Tells whether the removal covers one event or the following events of a series.
        span: EventSpan,
        /// The part of a recurring series that the removal covers.
        recurrence_scope: Option<RecurrenceMutationScope>,
    },
}

/// A request from the UI to the worker.
#[derive(Debug)]
pub enum WorkerCommand {
    /// Loads the whole cache window again and overrides the fetched coverage.
    Refresh,
    /// Loads one range again, even when the cache covers it.
    RefreshRange(RangeRequest),
    /// Shows or hides the calendar with this id in the views.
    SetCalendarEnabled(String, bool),
    /// Creates a calendar.
    CreateCalendar(CreateCalendarRequest),
    /// Renames a calendar.
    RenameCalendar(RenameCalendarRequest),
    /// Changes the color of a calendar.
    SetCalendarColor(SetCalendarColorRequest),
    /// Deletes a calendar.
    DeleteCalendar(DeleteCalendarRequest),
    /// An event change and its session. The worker tags each reply with the session.
    /// The `Box` keeps the command small, because the other variants are few bytes.
    MutateEvent {
        /// The session that tags each reply of the worker.
        session: u64,
        /// The event change to run.
        mutation: Box<EventMutation>,
    },
    /// Opens the link of an event in the default application.
    OpenUrl(String),
    /// Loads one range only when the cache does not cover it.
    EnsureRange(RangeRequest),
    /// Runs the commands one after the other. The details pane of the Calendar Manager saves
    /// the name and the color with one key.
    Sequence(Vec<Self>),
}

/// A result or a state change that the worker sends to the UI.
#[derive(Debug)]
pub enum WorkerUpdate {
    /// The worker starts or ends a synchronization.
    Syncing(bool),
    /// A window refresh ended without an error and changed no cache row, so it sent no snapshot.
    Synced,
    /// The connection state of the backend changed.
    BackendState(BackendState),
    /// A new snapshot of the cache is ready.
    Snapshot(Snapshot),
    /// The capabilities of the calendar store.
    CalendarCapabilities(CalendarCapabilities),
    /// The sources that can own a new calendar.
    CalendarSources(Vec<CalendarSource>),
    /// The provider created the calendar.
    CalendarCreateSucceeded(CalendarInfo),
    /// The provider rejected the new calendar.
    CalendarCreateFailed(CalendarError),
    /// The provider renamed the calendar.
    CalendarRenameSucceeded(CalendarInfo),
    /// The provider rejected the new name.
    CalendarRenameFailed(CalendarError),
    /// The provider changed the color of the calendar.
    CalendarColorSucceeded(CalendarInfo),
    /// The provider rejected the new color.
    CalendarColorFailed(CalendarError),
    /// The provider deleted the calendar.
    CalendarDeleteSucceeded(DeleteCalendarResponse),
    /// The provider rejected the deletion.
    CalendarDeleteFailed(CalendarError),
    /// The worker started the range with this request id.
    RangeStarted(u64),
    /// The worker loaded the range with this request id.
    RangeLoaded(u64),
    /// The range with this request id failed. The text is for the status line.
    RangeFailed(u64, String),
    /// The worker started the event change of `session`.
    MutationSaving {
        /// The session of the event change.
        session: u64,
    },
    /// The provider accepted the event change of `session`.
    MutationSucceeded {
        /// The session of the event change.
        session: u64,
        /// What the change did.
        effect: MutationEffect,
    },
    /// The event change of `session` failed. `error` is the text for the status line.
    MutationFailed {
        /// The session of the event change.
        session: u64,
        /// The error text for the status line.
        error: String,
    },
    /// A short message for the status line.
    Status(String),
    /// An error message for the status line.
    Error(String),
}

/// What a confirmed event change did. The UI reads the selection, the status and the undo
/// record from it. The worker reads the ranges to refresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MutationEffect {
    /// The provider created an event.
    Created {
        /// The event id that `EventKit` assigns.
        event_id: String,
        /// The start and the end of the new event in UTC.
        interval: (Timestamp, Timestamp),
    },
    /// The provider changed an event.
    Updated {
        /// The event id after the change.
        event_id: String,
        /// The start and the end of the event in UTC before the change.
        before_interval: (Timestamp, Timestamp),
        /// The start and the end of the event in UTC after the change.
        after_interval: (Timestamp, Timestamp),
        /// The part of a recurring series that the change covered.
        recurrence_scope: Option<RecurrenceMutationScope>,
    },
    /// The provider removed an event.
    Deleted {
        /// The id of the removed event.
        event_id: String,
        /// The start and the end of the removed event in UTC.
        interval: (Timestamp, Timestamp),
        /// The part of a recurring series that the removal covered.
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
    pub(super) const fn label(&self) -> &'static str {
        match self {
            Self::Created { .. } => "Event created",
            Self::Updated { .. } => "Event updated",
            Self::Deleted { .. } => "Event deleted",
        }
    }
}

/// Starts the background worker. `clock` gives the center of the cache window, so that the
/// worker and the UI agree on the current time.
///
/// The worker ends after the UI drops the command sender and the worker ran each waiting
/// command. The handle lets `main` wait for the last changes before the process exits.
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
    JoinHandle<()>,
) {
    let (commands_tx, commands_rx) = mpsc::unbounded_channel();
    let (updates_tx, updates_rx) = mpsc::unbounded_channel();
    let worker = WorkerTask {
        backend,
        cache,
        updates: updates_tx,
        clock,
        cache_past_days,
        cache_future_days,
        visible_range: Mutex::default(),
    };
    let refresh_period = std::time::Duration::from_secs(refresh_seconds.max(5));
    let handle = tokio::spawn(worker.run(commands_rx, refresh_period));
    (commands_tx, updates_rx, handle)
}

/// Skips each waiting range load before the last one, so that a held move key loads one range
/// and not one range per step. The other commands keep their order after the range.
///
/// A skipped `RefreshRange` of the same interval as the last load turns that load into a
/// `RefreshRange`, so that a retry of the visible range is not lost.
fn skip_stale_ranges(
    command: WorkerCommand,
    commands_rx: &mut mpsc::UnboundedReceiver<WorkerCommand>,
) -> Vec<WorkerCommand> {
    let Some((mut range, mut force)) = range_load(&command) else {
        return vec![command];
    };
    let mut others = Vec::new();
    while let Ok(next) = commands_rx.try_recv() {
        if let Some((next_range, next_force)) = range_load(&next) {
            let same = (next_range.start, next_range.end) == (range.start, range.end);
            force = next_force || (force && same);
            range = next_range;
        } else {
            others.push(next);
        }
    }
    let load = if force {
        WorkerCommand::RefreshRange(range)
    } else {
        WorkerCommand::EnsureRange(range)
    };
    std::iter::once(load).chain(others).collect()
}

/// Gives the request of a range load and tells if the load fetches a covered range too.
const fn range_load(command: &WorkerCommand) -> Option<(RangeRequest, bool)> {
    match command {
        WorkerCommand::EnsureRange(request) => Some((*request, false)),
        WorkerCommand::RefreshRange(request) => Some((*request, true)),
        _ => None,
    }
}

/// A half-open `[start, end)` event interval in UTC.
type Interval = (Timestamp, Timestamp);

/// The state of the worker task. Each command handler is a short method on it.
struct WorkerTask {
    backend: Arc<dyn CalendarBackend>,
    cache: Cache,
    updates: mpsc::UnboundedSender<WorkerUpdate>,
    clock: Clock,
    cache_past_days: u32,
    cache_future_days: u32,
    /// The last visible range that the UI asked for. A store change fetches its part outside
    /// the cache window again.
    visible_range: Mutex<Option<DateRange>>,
}

impl WorkerTask {
    /// Runs the worker loop until the UI drops the command sender. Then it ends the backend.
    async fn run(
        self,
        mut commands_rx: mpsc::UnboundedReceiver<WorkerCommand>,
        refresh_period: std::time::Duration,
    ) {
        let mut changes = self.backend.subscribe_changes();
        let mut backend_states = self.backend.subscribe_backend_state();
        // The first synchronize below refreshes the window. The periodic tick starts one period
        // later. It then does not repeat the startup work or race a store change in a test.
        let mut interval =
            tokio::time::interval_at(tokio::time::Instant::now() + refresh_period, refresh_period);
        let mut pending_change_refresh = None::<tokio::time::Instant>;
        self.synchronize(OutsideCoverage::Forget).await;
        loop {
            tokio::select! {
                command = commands_rx.recv() => {
                    // The channel gives each waiting command before the end.
                    let Some(command) = command else { break };
                    for command in skip_stale_ranges(command, &mut commands_rx) {
                        self.handle_command(command).await;
                    }
                }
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
                    self.updates.send_or_drop(WorkerUpdate::BackendState(state));
                }
                () = async {
                    match pending_change_refresh {
                        Some(deadline) => tokio::time::sleep_until(deadline).await,
                        None => std::future::pending::<()>().await,
                    }
                } => {
                    pending_change_refresh = None;
                    tracing::debug!(refresh = "started", scope = "cache-window", "cache eventkit_change");
                    self.synchronize(OutsideCoverage::Refetch).await;
                }
                _ = interval.tick() => self.synchronize(OutsideCoverage::Keep).await,
            }
        }
        self.backend.shutdown().await;
    }

    /// Refreshes the cache window around the current time. The loop and the commands share it.
    async fn synchronize(&self, outside: OutsideCoverage) {
        let now = self.now();
        let window = DateRange {
            start: now - SignedDuration::from_hours(i64::from(self.cache_past_days) * 24),
            end: now + SignedDuration::from_hours(i64::from(self.cache_future_days) * 24),
        };
        let visible = *self
            .visible_range
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        synchronize(
            &self.backend,
            &self.cache,
            &self.updates,
            window,
            outside,
            visible,
        )
        .await;
    }

    /// Remembers the range that the UI shows, so that a store change fetches it again.
    fn remember_visible_range(&self, request: RangeRequest) {
        *self
            .visible_range
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(DateRange {
            start: request.start,
            end: request.end,
        });
    }

    /// Reads the current instant from the app clock, so that a fixed clock controls the worker.
    fn now(&self) -> Timestamp {
        self.clock.zoned_now().timestamp()
    }

    /// Routes one UI command to its handler.
    async fn handle_command(&self, command: WorkerCommand) {
        match command {
            WorkerCommand::Refresh => self.synchronize(OutsideCoverage::Refetch).await,
            WorkerCommand::EnsureRange(request) => {
                self.remember_visible_range(request);
                load_visible_range(&self.backend, &self.cache, &self.updates, request, false).await;
            }
            WorkerCommand::RefreshRange(request) => {
                self.remember_visible_range(request);
                load_visible_range(&self.backend, &self.cache, &self.updates, request, true).await;
            }
            WorkerCommand::SetCalendarEnabled(id, enabled) => {
                self.set_calendar_enabled(&id, enabled);
            }
            WorkerCommand::CreateCalendar(request) => self.create_calendar(request).await,
            WorkerCommand::RenameCalendar(request) => self.rename_calendar(request).await,
            WorkerCommand::SetCalendarColor(request) => self.set_calendar_color(request).await,
            WorkerCommand::DeleteCalendar(request) => self.delete_calendar(request).await,
            WorkerCommand::MutateEvent { session, mutation } => {
                self.mutate_event(session, *mutation).await;
            }
            WorkerCommand::OpenUrl(url) => self.open_url(&url).await,
            WorkerCommand::Sequence(commands) => {
                for command in commands {
                    Box::pin(self.handle_command(command)).await;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
