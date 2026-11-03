//! The background worker. It talks to the backend and the cache and sends `WorkerUpdate`
//! values to the UI.

use crate::{
    app::Clock,
    backend::{BackendError, BackendState, CalendarBackend},
    cache::{Cache, DateRange},
    channel::SendOrDrop as _,
    model::{
        AlarmMutation, AuthorizationStatus, CalendarCapabilities, CalendarError, CalendarInfo,
        CalendarSource, CreateCalendarRequest, DeleteCalendarRequest, DeleteCalendarResponse,
        EventDraft, EventMutationTarget, EventSpan, EventTimeMutation, RecurrenceMutationScope,
        RenameCalendarRequest, SetCalendarColorRequest, Snapshot,
    },
    range::{RangeLoader, RangePriority, RangeReason, RangeRequest},
};
use chrono::{DateTime, Duration, Utc};
use std::sync::Arc;
use tokio::sync::mpsc;

/// One event change that the UI asks for. `App::dispatch` gives it a session before it leaves
/// the UI, so that the UI and the worker know one form per change.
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
    /// The event change of `session` failed; `error` is the text for the status line.
    MutationFailed {
        session: u64,
        error: String,
    },
    Status(String),
    Error(String),
}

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
    pub(super) fn event_id(&self) -> &str {
        match self {
            Self::Created { event_id, .. }
            | Self::Updated { event_id, .. }
            | Self::Deleted { event_id, .. } => event_id,
        }
    }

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
        // The initial synchronize below already refreshes authoritatively.
        // Schedule the periodic tick after one full period so it cannot race a
        // change-notification regression test or duplicate startup I/O.
        let mut interval =
            tokio::time::interval_at(tokio::time::Instant::now() + refresh_period, refresh_period);
        let mut pending_change_refresh = None::<tokio::time::Instant>;
        worker.synchronize(OutsideCoverage::Forget).await;
        loop {
            tokio::select! {
                Some(command) = commands_rx.recv() => worker.handle_command(command).await,
                _ = changes.recv() => {
                    // EventKit exposes only a store-wide notification, without a
                    // changed event or calendar identity. A refresh must therefore
                    // override existing fetched coverage; ordinary EnsureRange
                    // would otherwise consider a stale complete range loaded.
                    tracing::debug!(
                        changed_identity = "unavailable",
                        refresh = "scheduled",
                        delay_ms = 750,
                        coverage = "overridden",
                        "cache eventkit_change received"
                    );
                    // EventKit often emits a burst for one logical edit. Coalesce it
                    // without delaying input or an explicit refresh command.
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

/// What a refresh does with the fetched ranges outside the cache window. The window refresh
/// does not see changes there, so a range that stays marked as fetched shows stale events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutsideCoverage {
    /// Keep the ranges, so that a later store change still finds the range that the user views.
    Keep,
    /// Forget the ranges at startup, because the store can change while carl does not run.
    Forget,
    /// Forget the ranges and fetch them again at once, after a store change or a manual refresh.
    Refetch,
}

/// Owns the worker task state, so each command handler is a short method.
/// A half-open `[start, end)` event interval in UTC.
type Interval = (DateTime<Utc>, DateTime<Utc>);

struct WorkerTask {
    backend: Arc<dyn CalendarBackend>,
    cache: Cache,
    updates: mpsc::UnboundedSender<WorkerUpdate>,
    clock: Clock,
    cache_past_days: u32,
    cache_future_days: u32,
}

impl WorkerTask {
    /// Binds the cache window, so the select loop and the commands share one call.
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

    /// Routes one UI command; the select loop stays free of handler bodies.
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
            WorkerCommand::CreateCalendar(request) => self.create_calendar(request).await,
            WorkerCommand::RenameCalendar(request) => self.rename_calendar(request).await,
            WorkerCommand::SetCalendarColor(request) => self.set_calendar_color(request).await,
            WorkerCommand::DeleteCalendar(request) => self.delete_calendar(request).await,
            WorkerCommand::MutateEvent { session, mutation } => {
                self.mutate_event(session, *mutation).await;
            }
            WorkerCommand::OpenUrl(url) => self.open_url(&url).await,
        }
    }

    /// The sidebar toggle is a cache-only change; the UI needs the new snapshot.
    fn set_calendar_enabled(&self, id: &str, enabled: bool) {
        match self
            .cache
            .set_calendar_enabled(id, enabled)
            .and_then(|()| self.cache.load_snapshot())
        {
            Ok(snapshot) => self.updates.send_or_drop(WorkerUpdate::Snapshot(snapshot)),
            Err(error) => self
                .updates
                .send_or_drop(WorkerUpdate::Error(error.to_string())),
        }
    }

    /// A new calendar changes the metadata, so the cache refreshes after success.
    async fn create_calendar(&self, request: CreateCalendarRequest) {
        self.updates.send_or_drop(WorkerUpdate::CalendarSaving);
        match self.backend.create_calendar(request).await {
            Ok(calendar) => {
                self.updates
                    .send_or_drop(WorkerUpdate::CalendarCreateSucceeded(calendar));
                refresh_calendar_metadata(
                    &self.backend,
                    &self.cache,
                    &self.updates,
                    "Calendar created",
                )
                .await;
            }
            Err(error) => {
                self.updates
                    .send_or_drop(WorkerUpdate::CalendarCreateFailed(
                        calendar_error_from_backend(error),
                    ));
            }
        }
    }

    /// A rename changes the metadata, so the cache refreshes after success.
    async fn rename_calendar(&self, request: RenameCalendarRequest) {
        self.updates.send_or_drop(WorkerUpdate::CalendarSaving);
        match self.backend.rename_calendar(request).await {
            Ok(calendar) => {
                self.updates
                    .send_or_drop(WorkerUpdate::CalendarRenameSucceeded(calendar));
                refresh_calendar_metadata(
                    &self.backend,
                    &self.cache,
                    &self.updates,
                    "Calendar renamed",
                )
                .await;
            }
            Err(error) => {
                self.updates
                    .send_or_drop(WorkerUpdate::CalendarRenameFailed(
                        calendar_error_from_backend(error),
                    ));
            }
        }
    }

    /// A color change alters the metadata, so the cache refreshes after success.
    async fn set_calendar_color(&self, request: SetCalendarColorRequest) {
        self.updates.send_or_drop(WorkerUpdate::CalendarSaving);
        match self.backend.set_calendar_color(request).await {
            Ok(calendar) => {
                self.updates
                    .send_or_drop(WorkerUpdate::CalendarColorSucceeded(calendar));
                refresh_calendar_metadata(
                    &self.backend,
                    &self.cache,
                    &self.updates,
                    "Calendar color changed",
                )
                .await;
            }
            Err(error) => {
                self.updates.send_or_drop(WorkerUpdate::CalendarColorFailed(
                    calendar_error_from_backend(error),
                ));
            }
        }
    }

    /// A deletion changes the metadata, so the cache refreshes after success.
    async fn delete_calendar(&self, request: DeleteCalendarRequest) {
        match self.backend.delete_calendar(request).await {
            Ok(response) => {
                self.updates
                    .send_or_drop(WorkerUpdate::CalendarDeleteSucceeded(response));
                refresh_calendar_metadata(
                    &self.backend,
                    &self.cache,
                    &self.updates,
                    "Calendar deleted",
                )
                .await;
            }
            Err(error) => {
                self.updates
                    .send_or_drop(WorkerUpdate::CalendarDeleteFailed(
                        calendar_error_from_backend(error),
                    ));
            }
        }
    }

    /// Routes one event change, so that each change has one handler and one session tag.
    async fn mutate_event(&self, session: u64, mutation: EventMutation) {
        match mutation {
            EventMutation::Create { event } => self.create_event(session, event).await,
            EventMutation::Update {
                event,
                span,
                recurrence_scope,
                alarms,
                time_mutation,
            } => {
                self.update_event(
                    session,
                    event,
                    span,
                    recurrence_scope,
                    alarms,
                    time_mutation,
                )
                .await;
            }
            EventMutation::Delete {
                event_id,
                span,
                recurrence_scope,
            } => {
                self.delete_event(session, event_id, span, recurrence_scope)
                    .await;
            }
        }
    }

    /// The session tag lets the UI drop a result whose editor is gone.
    async fn create_event(&self, session: u64, event: EventDraft) {
        self.updates
            .send_or_drop(WorkerUpdate::MutationSaving { session });
        match self.backend.create_event(event).await {
            Ok(created) => {
                let effect = MutationEffect::Created {
                    event_id: created.id.clone(),
                    interval: (created.start, created.end),
                };
                self.updates.send_or_drop(WorkerUpdate::MutationSucceeded {
                    session,
                    effect: effect.clone(),
                });
                refresh_mutation_effect(&self.backend, &self.cache, &self.updates, &effect).await;
            }
            Err(error) => {
                self.updates.send_or_drop(WorkerUpdate::MutationFailed {
                    session,
                    error: format!("Unable to save event: {error}"),
                });
            }
        }
    }

    /// The session tag lets the UI drop a result whose editor is gone.
    async fn update_event(
        &self,
        session: u64,
        event: EventDraft,
        span: EventSpan,
        recurrence_scope: Option<RecurrenceMutationScope>,
        alarms: AlarmMutation,
        time_mutation: EventTimeMutation,
    ) {
        self.updates
            .send_or_drop(WorkerUpdate::MutationSaving { session });
        let before = self.cached_interval(event.occurrence_id.as_deref());
        match self
            .backend
            .update_event(event, span, alarms, time_mutation)
            .await
        {
            Ok(updated) => {
                let effect = MutationEffect::Updated {
                    event_id: updated.id.clone(),
                    before_interval: before
                        .as_ref()
                        .ok()
                        .copied()
                        .flatten()
                        .unwrap_or((updated.start, updated.end)),
                    after_interval: (updated.start, updated.end),
                    recurrence_scope,
                };
                self.updates.send_or_drop(WorkerUpdate::MutationSucceeded {
                    session,
                    effect: effect.clone(),
                });
                if let Err(error) = &before {
                    self.report_unread_slot(error);
                }
                refresh_mutation_effect(&self.backend, &self.cache, &self.updates, &effect).await;
            }
            Err(error) => {
                self.updates.send_or_drop(WorkerUpdate::MutationFailed {
                    session,
                    error: format!("Unable to save event: {error}"),
                });
            }
        }
    }

    /// The pre-update interval lets the refresh cover the slot the event leaves.
    fn cached_interval(&self, id: Option<&str>) -> Result<Option<Interval>, String> {
        let Some(id) = id else {
            return Ok(None);
        };
        let snapshot = self
            .cache
            .load_snapshot()
            .map_err(|error| error.to_string())?;
        Ok(snapshot
            .events
            .into_iter()
            .find(|item| item.id == id)
            .map(|item| (item.start, item.end)))
    }

    /// Runs after the success update, because the success status replaces an earlier error.
    fn report_unread_slot(&self, error: &str) {
        tracing::warn!(%error, "the cache read before an event update failed");
        self.updates.send_or_drop(WorkerUpdate::Error(format!(
            "Event saved, but its old time slot stays stale until the next sync: {error}"
        )));
    }

    /// Resolves the provider target of a delete from the cache, so that the UI never sends it.
    async fn delete_cached_event(
        &self,
        id: &str,
        span: EventSpan,
    ) -> (Option<(DateTime<Utc>, DateTime<Utc>)>, Result<(), String>) {
        let snapshot = match self.cache.load_snapshot() {
            Ok(snapshot) => snapshot,
            Err(error) => return (None, Err(format!("local cache could not be read: {error}"))),
        };
        let selected = snapshot.events.into_iter().find(|item| item.id == id);
        let before = selected.as_ref().map(|item| (item.start, item.end));
        let target = selected.and_then(|event| {
            event.provider_id.map(|provider_id| EventMutationTarget {
                provider_id,
                calendar_id: event.calendar_id,
                occurrence_start: event.start,
            })
        });
        let result = match target {
            Some(target) => self
                .backend
                .delete_event(target, span)
                .await
                .map_err(|error| error.to_string()),
            None => Err(BackendError::Invalid(
                "event provider identity is unavailable; refresh before deleting".into(),
            )
            .to_string()),
        };
        (before, result)
    }

    /// The session tag lets the UI drop a result whose editor is gone.
    async fn delete_event(
        &self,
        session: u64,
        id: String,
        span: EventSpan,
        recurrence_scope: Option<RecurrenceMutationScope>,
    ) {
        self.updates
            .send_or_drop(WorkerUpdate::MutationSaving { session });
        let (before, result) = self.delete_cached_event(&id, span).await;
        match result {
            Ok(()) => {
                if let Some(interval) = before {
                    let effect = MutationEffect::Deleted {
                        event_id: id,
                        interval,
                        recurrence_scope,
                    };
                    self.updates.send_or_drop(WorkerUpdate::MutationSucceeded {
                        session,
                        effect: effect.clone(),
                    });
                    refresh_mutation_effect(&self.backend, &self.cache, &self.updates, &effect)
                        .await;
                } else {
                    self.updates.send_or_drop(WorkerUpdate::MutationSucceeded {
                        session,
                        effect: MutationEffect::Deleted {
                            event_id: id,
                            interval: (self.now(), self.now() + Duration::days(1)),
                            recurrence_scope,
                        },
                    });
                }
            }
            Err(error) => {
                self.updates.send_or_drop(WorkerUpdate::MutationFailed {
                    session,
                    error: format!("Unable to delete event: {error}"),
                });
            }
        }
    }

    /// Event links open in the default macOS handler, outside the terminal.
    async fn open_url(&self, url: &str) {
        if !is_openable_link(url) {
            self.updates.send_or_drop(WorkerUpdate::Error(
                "Carl opens only http, https and mailto links".into(),
            ));
            return;
        }
        let status = tokio::process::Command::new("open")
            .arg("--")
            .arg(url)
            .status()
            .await;
        match status {
            Ok(status) if status.success() => {
                self.updates
                    .send_or_drop(WorkerUpdate::Status("Opened event link".into()));
            }
            Ok(status) => {
                self.updates.send_or_drop(WorkerUpdate::Error(format!(
                    "macOS open exited with {status}"
                )));
            }
            Err(error) => {
                self.updates
                    .send_or_drop(WorkerUpdate::Error(format!("Could not open link: {error}")));
            }
        }
    }
}

/// Accepts only web and mail links. An invite controls the URL, and `open` also starts an
/// app, a `.command` script or an option such as `-a`.
fn is_openable_link(url: &str) -> bool {
    url.split_once(':').is_some_and(|(scheme, _)| {
        ["http", "https", "mailto"]
            .iter()
            .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
    })
}

fn calendar_error_from_backend(error: BackendError) -> CalendarError {
    match error {
        BackendError::Calendar(error) => error,
        BackendError::PermissionDenied => CalendarError::PermissionDenied,
        BackendError::Unsupported(_) => CalendarError::Unsupported,
        _ => CalendarError::Internal,
    }
}

/// Reloads the calendar list after a calendar change; `action` names the change in errors.
async fn refresh_calendar_metadata(
    backend: &Arc<dyn CalendarBackend>,
    cache: &Cache,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    action: &str,
) {
    match backend.calendars().await {
        Ok(calendars) => match cache
            .save_calendars(&calendars)
            .and_then(|()| cache.load_snapshot())
        {
            Ok(snapshot) => {
                updates.send_or_drop(WorkerUpdate::Snapshot(snapshot));
            }
            Err(error) => {
                updates.send_or_drop(WorkerUpdate::Error(format!(
                    "{action}, but local metadata refresh failed: {error}"
                )));
            }
        },
        Err(error) => {
            updates.send_or_drop(WorkerUpdate::Error(format!(
                "{action}, but metadata refresh failed: {error}"
            )));
        }
    }
}

async fn refresh_mutation_effect(
    backend: &Arc<dyn CalendarBackend>,
    cache: &Cache,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    effect: &MutationEffect,
) {
    const MARGIN_HOURS: i64 = 24;
    let (intervals, future_start) = match effect {
        MutationEffect::Created { interval, .. } => (vec![*interval], None),
        MutationEffect::Deleted {
            interval,
            recurrence_scope,
            ..
        } => (
            vec![*interval],
            (*recurrence_scope == Some(RecurrenceMutationScope::FutureEvents))
                .then_some(interval.0),
        ),
        MutationEffect::Updated {
            before_interval,
            after_interval,
            recurrence_scope,
            ..
        } => (
            vec![*before_interval, *after_interval],
            (*recurrence_scope == Some(RecurrenceMutationScope::FutureEvents))
                .then_some(before_interval.0),
        ),
    };
    // Ordinary and ThisEvent changes retain their narrow refreshes. When a
    // FutureEvents suffix is already covered, replay precisely those compact
    // segments instead: extending a safety margin into their gaps would turn
    // previously unloaded time into fetched coverage.
    let (refreshes, refreshes_are_covered) = if let Some(start) = future_start {
        match cache.fetched_ranges_from(start) {
            Ok(covered) if !covered.is_empty() => (
                covered
                    .into_iter()
                    .map(|range| (range.start, range.end))
                    .collect(),
                true,
            ),
            Ok(_) => (intervals, false),
            Err(error) => {
                updates.send_or_drop(WorkerUpdate::Error(format!(
                    "Event saved, but reading loaded future coverage failed: {error}"
                )));
                return;
            }
        }
    } else {
        (intervals, false)
    };
    let loader = RangeLoader::new(Arc::clone(backend), cache.clone());
    for (start, end) in refreshes {
        let request = RangeRequest {
            id: 0,
            start: if refreshes_are_covered {
                start
            } else {
                start - Duration::hours(MARGIN_HOURS)
            },
            end: if refreshes_are_covered {
                end
            } else {
                end + Duration::hours(MARGIN_HOURS)
            },
            all_day_range: None,
            reason: RangeReason::EventKitChange,
            priority: RangePriority::Critical,
        };
        match loader.refresh_range(request).await {
            Ok(snapshot) => {
                updates.send_or_drop(WorkerUpdate::Snapshot(snapshot));
            }
            Err(error) => {
                updates.send_or_drop(WorkerUpdate::Error(format!(
                    "Event saved, but refreshing its range failed: {error}"
                )));
            }
        }
    }
}

async fn load_visible_range(
    backend: &Arc<dyn CalendarBackend>,
    cache: &Cache,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    request: RangeRequest,
    force_refresh: bool,
) {
    updates.send_or_drop(WorkerUpdate::RangeStarted(request.id));
    let loader = RangeLoader::new(Arc::clone(backend), cache.clone());
    let result = if force_refresh {
        loader.refresh_range(request).await
    } else {
        loader.ensure_range(request).await
    };
    match result {
        Ok(snapshot) => {
            updates.send_or_drop(WorkerUpdate::Snapshot(snapshot));
            updates.send_or_drop(WorkerUpdate::RangeLoaded(request.id));
        }
        Err(error) => {
            updates.send_or_drop(WorkerUpdate::RangeFailed(
                request.id,
                format!("Could not load requested range: {error}"),
            ));
        }
    }
}

/// Sends one message for all metadata failures, because the UI shows one status at a time.
async fn load_calendar_metadata(
    backend: &Arc<dyn CalendarBackend>,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
) {
    let mut failures = Vec::new();
    match backend.calendar_capabilities().await {
        Ok(capabilities) => updates.send_or_drop(WorkerUpdate::CalendarCapabilities(capabilities)),
        Err(error) => failures.push(format!("capabilities: {error}")),
    }
    match backend.calendar_sources().await {
        Ok(sources) => updates.send_or_drop(WorkerUpdate::CalendarSources(sources)),
        Err(error) => failures.push(format!("sources: {error}")),
    }
    if !failures.is_empty() {
        updates.send_or_drop(WorkerUpdate::Error(format!(
            "Could not load calendar metadata: {}",
            failures.join("; ")
        )));
    }
}

/// Fetches the released ranges again, so that a viewed range outside the window shows the
/// store change at once. A range that fails stays unfetched, and the next view retries it.
async fn refetch_outside_window(
    loader: &RangeLoader,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    released: Vec<DateRange>,
) -> Result<(), String> {
    for range in released {
        let snapshot = loader
            .refresh_range(RangeRequest {
                id: 0,
                start: range.start,
                end: range.end,
                all_day_range: None,
                reason: RangeReason::EventKitChange,
                priority: RangePriority::Background,
            })
            .await?;
        updates.send_or_drop(WorkerUpdate::Snapshot(snapshot));
    }
    Ok(())
}

async fn synchronize(
    backend: &Arc<dyn CalendarBackend>,
    cache: &Cache,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    window: DateRange,
    outside: OutsideCoverage,
) {
    updates.send_or_drop(WorkerUpdate::Syncing(true));
    let result = async {
        let mut authorization = backend.authorization_status().await.map_err(|e| e.to_string())?;
        if authorization == AuthorizationStatus::NotDetermined {
            updates.send_or_drop(WorkerUpdate::Status("Carl requires access to macOS calendars.".into()));
            authorization = backend.request_access().await.map_err(|e| e.to_string())?;
        }
        cache.save_authorization(authorization).map_err(|e| e.to_string())?;
        if authorization != AuthorizationStatus::FullAccess {
            return Err(match authorization {
                AuthorizationStatus::Denied => "Calendar access denied. Enable it in System Settings → Privacy & Security → Calendars.".into(),
                AuthorizationStatus::Restricted => "Calendar access is restricted by macOS policy.".into(),
                AuthorizationStatus::WriteOnly => "Full Calendar access is required to browse events.".into(),
                _ => "Calendar access is not available.".into(),
            });
        }
        load_calendar_metadata(backend, updates).await;
        let DateRange { start, end } = window;
        tracing::debug!(
            range_start = %start.to_rfc3339(),
            range_end = %end.to_rfc3339(),
            fetched_ranges = "overridden",
            "cache refresh authoritative"
        );
        let loader = RangeLoader::new(Arc::clone(backend), cache.clone());
        let snapshot = loader
            .refresh_range(RangeRequest {
                id: 0,
                start,
                end,
                all_day_range: None,
                reason: RangeReason::BackgroundRefresh,
                priority: RangePriority::Background,
            })
            .await?;
        updates.send_or_drop(WorkerUpdate::Snapshot(snapshot));
        tracing::debug!(snapshot = "updated", "cache refresh completed");
        if outside != OutsideCoverage::Keep {
            let released = cache
                .forget_coverage_outside(start, end)
                .map_err(|error| error.to_string())?;
            if outside == OutsideCoverage::Refetch {
                refetch_outside_window(&loader, updates, released).await?;
            }
        }
        Ok::<(), String>(())
    }.await;
    if let Err(error) = result {
        updates.send_or_drop(WorkerUpdate::Error(error));
    }
    updates.send_or_drop(WorkerUpdate::Syncing(false));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::App, config::Config, model::Event};

    #[test]
    fn the_boxed_event_change_keeps_the_worker_command_small() {
        // The command moves through the channel. The large event payload stays on the heap.
        let command = size_of::<WorkerCommand>();
        let mutation = size_of::<EventMutation>();
        assert!(command < mutation, "{command} bytes, {mutation} bytes");
    }

    #[tokio::test]
    async fn eventkit_change_refreshes_a_complete_but_stale_cache_range() {
        let backend = Arc::new(crate::backend::MockBackend::seeded());
        let template = backend
            .events(
                Utc::now() - Duration::days(1),
                Utc::now() + Duration::days(1),
                &[],
            )
            .await
            .unwrap()
            .into_iter()
            .find(|event| !event.all_day)
            .unwrap();
        let provider_events = (0..8)
            .map(|index| {
                let mut event = template.clone();
                event.id = format!("change-refresh-{index}");
                event.start = Utc::now() + Duration::minutes(10 + i64::from(index) * 30);
                event.end = event.start + Duration::minutes(20);
                event
            })
            .collect::<Vec<_>>();
        backend.set_events_for_test(provider_events[..4].to_vec());
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let (commands, mut updates) = spawn_worker(
            Arc::<crate::backend::MockBackend>::clone(&backend),
            cache.clone(),
            Clock::System,
            3600,
            1,
            1,
        );

        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                if let Some(WorkerUpdate::Snapshot(snapshot)) = updates.recv().await
                    && snapshot.events.len() == 4
                {
                    break;
                }
            }
        })
        .await
        .expect("initial stale snapshot must load");
        assert!(cache.stats().unwrap().fetched_range_count > 0);

        backend.set_events_for_test(provider_events);
        backend.notify_change_for_test();
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                if let Some(WorkerUpdate::Snapshot(snapshot)) = updates.recv().await
                    && snapshot.events.len() == 8
                {
                    break;
                }
            }
        })
        .await
        .expect("store change must authoritatively refresh stale coverage");

        assert_eq!(cache.load_snapshot().unwrap().events.len(), 8);
        drop(commands);
    }

    /// A timed mock event three years from now, far outside a one-day cache window.
    async fn event_in_three_years(backend: &crate::backend::MockBackend) -> Event {
        let mut event = backend
            .events(
                Utc::now() - Duration::days(1),
                Utc::now() + Duration::days(1),
                &[],
            )
            .await
            .unwrap()
            .into_iter()
            .find(|event| !event.all_day)
            .unwrap();
        "three-years-ahead".clone_into(&mut event.id);
        event.start = Utc::now() + Duration::days(3 * 365);
        event.end = event.start + Duration::hours(1);
        event
    }

    /// Waits for the first snapshot that `accept` takes.
    async fn wait_for_snapshot(
        updates: &mut mpsc::UnboundedReceiver<WorkerUpdate>,
        accept: impl Fn(&Snapshot) -> bool,
        expectation: &str,
    ) {
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            loop {
                if let Some(WorkerUpdate::Snapshot(snapshot)) = updates.recv().await
                    && accept(&snapshot)
                {
                    break;
                }
            }
        })
        .await
        .expect(expectation);
    }

    /// Views a range outside a one-day window, waits for `ticks` periodic refreshes, then
    /// deletes the event in the store and waits until the snapshot drops it.
    async fn store_change_after_a_view(refresh_seconds: u64, ticks: usize) {
        let backend = Arc::new(crate::backend::MockBackend::seeded());
        let late = event_in_three_years(&backend).await;
        backend.set_events_for_test(vec![late.clone()]);
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let (commands, mut updates) = spawn_worker(
            Arc::<crate::backend::MockBackend>::clone(&backend),
            cache.clone(),
            Clock::System,
            refresh_seconds,
            1,
            1,
        );
        wait_for_snapshot(&mut updates, |_| true, "initial snapshot must load").await;
        let (start, end) = (
            late.start - Duration::days(1),
            late.start + Duration::days(1),
        );
        commands.send_or_drop(WorkerCommand::EnsureRange(RangeRequest {
            id: 1,
            start,
            end,
            all_day_range: None,
            reason: RangeReason::VisibleDay,
            priority: RangePriority::Interactive,
        }));
        let has_late =
            |snapshot: &Snapshot| snapshot.events.iter().any(|event| event.id == late.id);
        wait_for_snapshot(&mut updates, has_late, "the viewed range must load").await;
        for _ in 0..ticks {
            tokio::time::timeout(std::time::Duration::from_secs(10), async {
                while !matches!(updates.recv().await, Some(WorkerUpdate::Syncing(true))) {}
                while !matches!(updates.recv().await, Some(WorkerUpdate::Syncing(false))) {}
            })
            .await
            .expect("the periodic refresh must run");
        }
        assert!(cache.range_is_fetched(start, end).unwrap());

        backend.set_events_for_test(vec![]);
        backend.notify_change_for_test();
        wait_for_snapshot(
            &mut updates,
            |snapshot| !has_late(snapshot),
            "a store change must refetch the viewed range outside the window",
        )
        .await;
        drop(commands);
    }

    #[tokio::test]
    async fn store_change_refetches_a_viewed_range_outside_the_cache_window() {
        store_change_after_a_view(3600, 0).await;
    }

    #[tokio::test]
    async fn store_change_after_a_periodic_tick_refetches_the_viewed_outside_range() {
        // The worker raises a shorter period to 5 seconds.
        store_change_after_a_view(5, 1).await;
    }

    #[tokio::test]
    async fn startup_forgets_the_coverage_outside_the_cache_window() {
        let backend = Arc::new(crate::backend::MockBackend::seeded());
        let late = event_in_three_years(&backend).await;
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let (start, end) = (
            late.start - Duration::days(1),
            late.start + Duration::days(1),
        );
        cache.replace_events(start, end, &[late]).unwrap();
        let (commands, mut updates) = spawn_worker(
            Arc::<crate::backend::MockBackend>::clone(&backend),
            cache.clone(),
            Clock::System,
            3600,
            1,
            1,
        );
        tokio::time::timeout(std::time::Duration::from_secs(3), async {
            while !matches!(updates.recv().await, Some(WorkerUpdate::Syncing(false))) {}
        })
        .await
        .expect("the startup refresh must end");
        assert!(!cache.range_is_fetched(start, end).unwrap());
        drop(commands);
    }

    #[tokio::test]
    async fn future_events_refresh_reconciles_only_loaded_suffix_segments() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut source = backend
            .events(
                Utc::now() - Duration::days(1),
                Utc::now() + Duration::days(1),
                &[],
            )
            .await
            .unwrap()
            .into_iter()
            .find(|event| event.id == "mock-standup")
            .unwrap();
        let start = source.start;
        let start_date = start.date_naive();
        source.all_day = true;
        source.all_day_start_date = Some(start_date);
        source.all_day_end_date_exclusive = Some(start_date + Duration::days(1));
        let occurrence = |id: &str, day: i64| {
            let mut event = source.clone();
            event.id = id.into();
            event.start = start + Duration::days(day);
            event.end = event.start + Duration::days(1);
            event.all_day_start_date = Some(start_date + Duration::days(day));
            event.all_day_end_date_exclusive = Some(start_date + Duration::days(day + 1));
            event
        };
        let original = [0, 1, 2, 3, 5]
            .into_iter()
            .enumerate()
            .map(|(index, day)| occurrence(&format!("A{}", index + 1), day))
            .collect::<Vec<_>>();
        let authoritative = vec![
            original[0].clone(),
            original[1].clone(),
            occurrence("B3", 2),
            occurrence("B4", 3),
            occurrence("B5", 5),
        ];
        backend.set_events_for_test(authoritative);

        let dir = tempfile::tempdir().unwrap();
        let cache = Cache::open(dir.path().join("cache.db")).unwrap();
        cache.save_calendars(&calendars).unwrap();
        // Two loaded segments with an intentional one-day hole. The second
        // segment proves FutureEvents refreshes coverage beyond the selected
        // occurrence without loading the gap.
        cache
            .replace_events(start, start + Duration::days(4), &original[..4])
            .unwrap();
        cache
            .replace_events(
                start + Duration::days(5),
                start + Duration::days(6),
                &original[4..],
            )
            .unwrap();
        let (updates, mut receiver) = mpsc::unbounded_channel();
        let effect = MutationEffect::Updated {
            event_id: "B3".into(),
            before_interval: (original[2].start, original[2].end),
            after_interval: (
                start + Duration::days(2),
                start + Duration::days(2) + Duration::minutes(30),
            ),
            recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
        };
        let backend: Arc<dyn CalendarBackend> = Arc::new(backend);
        refresh_mutation_effect(&backend, &cache, &updates, &effect).await;
        while receiver.try_recv().is_ok() {}

        let ids = cache
            .load_snapshot()
            .unwrap()
            .events
            .into_iter()
            .map(|event| event.id)
            .collect::<Vec<_>>();
        assert_eq!(ids, vec!["A1", "A2", "B3", "B4", "B5"]);
        assert!(
            cache
                .load_snapshot()
                .unwrap()
                .events
                .iter()
                .all(|event| event.all_day_date_range().is_some()),
            "split-series reconciliation must retain trusted all-day identity"
        );
        assert!(
            !cache
                .range_is_fetched(start + Duration::days(4), start + Duration::days(5))
                .unwrap()
        );
    }

    /// Wraps the mock and fails the calendar metadata calls of the worker.
    struct FailingMetadataBackend {
        inner: crate::backend::MockBackend,
        fail_calendars: bool,
    }

    impl FailingMetadataBackend {
        fn failure(name: &str) -> BackendError {
            BackendError::Unavailable(format!("{name} test failure"))
        }
    }

    #[async_trait::async_trait]
    impl CalendarBackend for FailingMetadataBackend {
        async fn authorization_status(&self) -> Result<AuthorizationStatus, BackendError> {
            self.inner.authorization_status().await
        }
        async fn request_access(&self) -> Result<AuthorizationStatus, BackendError> {
            self.inner.request_access().await
        }
        async fn calendars(&self) -> Result<Vec<CalendarInfo>, BackendError> {
            if self.fail_calendars {
                return Err(Self::failure("calendars"));
            }
            self.inner.calendars().await
        }
        async fn calendar_capabilities(&self) -> Result<CalendarCapabilities, BackendError> {
            Err(Self::failure("capabilities"))
        }
        async fn calendar_sources(&self) -> Result<Vec<CalendarSource>, BackendError> {
            Err(Self::failure("sources"))
        }
        async fn create_calendar(
            &self,
            request: CreateCalendarRequest,
        ) -> Result<crate::model::CreateCalendarResponse, BackendError> {
            self.inner.create_calendar(request).await
        }
        async fn rename_calendar(
            &self,
            request: RenameCalendarRequest,
        ) -> Result<crate::model::RenameCalendarResponse, BackendError> {
            self.inner.rename_calendar(request).await
        }
        async fn set_calendar_color(
            &self,
            request: SetCalendarColorRequest,
        ) -> Result<crate::model::SetCalendarColorResponse, BackendError> {
            self.inner.set_calendar_color(request).await
        }
        async fn delete_calendar(
            &self,
            request: DeleteCalendarRequest,
        ) -> Result<DeleteCalendarResponse, BackendError> {
            self.inner.delete_calendar(request).await
        }
        async fn events(
            &self,
            start: DateTime<Utc>,
            end: DateTime<Utc>,
            calendar_ids: &[String],
        ) -> Result<Vec<Event>, BackendError> {
            self.inner.events(start, end, calendar_ids).await
        }
        async fn fetch_events(
            &self,
            request: crate::model::FetchRequest,
            calendar_ids: &[String],
        ) -> Result<Vec<Event>, BackendError> {
            self.inner.fetch_events(request, calendar_ids).await
        }
        async fn create_event(&self, event: EventDraft) -> Result<Event, BackendError> {
            self.inner.create_event(event).await
        }
        async fn update_event(
            &self,
            event: EventDraft,
            span: EventSpan,
            alarms: AlarmMutation,
            time_mutation: EventTimeMutation,
        ) -> Result<Event, BackendError> {
            self.inner
                .update_event(event, span, alarms, time_mutation)
                .await
        }
        async fn delete_event(
            &self,
            target: EventMutationTarget,
            span: EventSpan,
        ) -> Result<(), BackendError> {
            self.inner.delete_event(target, span).await
        }
        async fn respond_to_invitation(
            &self,
            id: &str,
            response: crate::model::InvitationResponse,
        ) -> Result<(), BackendError> {
            self.inner.respond_to_invitation(id, response).await
        }
        fn subscribe_changes(&self) -> tokio::sync::broadcast::Receiver<()> {
            self.inner.subscribe_changes()
        }
        fn subscribe_backend_state(&self) -> tokio::sync::broadcast::Receiver<BackendState> {
            self.inner.subscribe_backend_state()
        }
    }

    /// Builds a worker on a temporary cache; the directory must outlive the worker.
    fn failing_metadata_worker(
        fail_calendars: bool,
    ) -> (
        WorkerTask,
        mpsc::UnboundedReceiver<WorkerUpdate>,
        tempfile::TempDir,
    ) {
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let (updates, receiver) = mpsc::unbounded_channel();
        let worker = WorkerTask {
            backend: Arc::new(FailingMetadataBackend {
                inner: crate::backend::MockBackend::seeded(),
                fail_calendars,
            }),
            cache,
            updates,
            clock: Clock::System,
            cache_past_days: 1,
            cache_future_days: 1,
        };
        (worker, receiver, directory)
    }

    /// Collects the error texts that the worker sent so far.
    fn drain_errors(receiver: &mut mpsc::UnboundedReceiver<WorkerUpdate>) -> Vec<String> {
        std::iter::from_fn(|| receiver.try_recv().ok())
            .filter_map(|update| match update {
                WorkerUpdate::Error(message) => Some(message),
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn calendar_metadata_refresh_errors_name_the_calendar_action() {
        let (worker, mut receiver, _directory) = failing_metadata_worker(true);
        worker
            .create_calendar(CreateCalendarRequest {
                title: "Created".into(),
                color: "#336699".into(),
                source_id: "mock-work".into(),
            })
            .await;
        worker
            .rename_calendar(RenameCalendarRequest {
                calendar_id: "work".into(),
                title: "Renamed".into(),
            })
            .await;
        worker
            .set_calendar_color(SetCalendarColorRequest {
                calendar_id: "work".into(),
                color: "#336699".into(),
            })
            .await;
        worker
            .delete_calendar(DeleteCalendarRequest {
                calendar_id: "calendar-delete-test".into(),
            })
            .await;
        let errors = drain_errors(&mut receiver);
        let prefixes = errors
            .iter()
            .map(|message| message.split(", but").next().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            prefixes,
            [
                "Calendar created",
                "Calendar renamed",
                "Calendar color changed",
                "Calendar deleted"
            ],
            "{errors:?}"
        );
        assert!(
            errors
                .iter()
                .all(|message| message.contains("metadata refresh failed")),
            "{errors:?}"
        );
    }

    #[tokio::test]
    async fn synchronize_reports_metadata_errors_and_still_loads_events() {
        let (worker, mut receiver, _directory) = failing_metadata_worker(false);
        worker.synchronize(OutsideCoverage::Forget).await;
        let updates = std::iter::from_fn(|| receiver.try_recv().ok()).collect::<Vec<_>>();
        let errors = updates
            .iter()
            .filter_map(|update| match update {
                WorkerUpdate::Error(message) => Some(message.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        // The UI shows one status at a time, so both failures share one message.
        assert_eq!(
            errors,
            ["Could not load calendar metadata: \
                 capabilities: calendar service is unavailable: capabilities test failure; \
                 sources: calendar service is unavailable: sources test failure"]
        );
        assert!(
            updates
                .iter()
                .any(|update| matches!(update, WorkerUpdate::Snapshot(_))),
            "the event sync must continue after a metadata error"
        );
        assert!(matches!(updates.last(), Some(WorkerUpdate::Syncing(false))));
    }

    #[tokio::test]
    async fn open_url_refuses_every_scheme_except_web_and_mail_links() {
        let (worker, mut receiver, _directory) = failing_metadata_worker(false);
        for url in [
            "file:///carl-test-missing/Invite.app",
            "file:///carl-test-missing/x.command",
            "-carl-test-missing",
            "javascript:alert(1)",
        ] {
            worker.open_url(url).await;
            assert_eq!(
                drain_errors(&mut receiver),
                ["Carl opens only http, https and mailto links"],
                "{url}"
            );
        }
        for url in [
            "https://example.com/meeting",
            "HTTP://example.com",
            "mailto:team@example.com",
        ] {
            assert!(is_openable_link(url), "{url}");
        }
    }

    #[tokio::test]
    async fn delete_reports_the_cache_error_instead_of_a_missing_identity() {
        let (worker, mut receiver, directory) = failing_metadata_worker(false);
        // A second connection drops a table, so `load_snapshot` fails.
        rusqlite::Connection::open(directory.path().join("cache.db"))
            .unwrap()
            .execute_batch("DROP TABLE events;")
            .unwrap();
        worker
            .delete_event(7, "mock-review".into(), EventSpan::ThisEvent, None)
            .await;
        let failure = std::iter::from_fn(|| receiver.try_recv().ok())
            .find_map(|update| match update {
                WorkerUpdate::MutationFailed { session: 7, error } => Some(error),
                _ => None,
            })
            .expect("the delete must fail");
        assert!(
            failure.starts_with("Unable to delete event: local cache could not be read"),
            "{failure}"
        );
        assert!(!failure.contains("provider identity"), "{failure}");
    }

    #[tokio::test]
    async fn update_with_an_unreadable_cache_saves_and_keeps_the_error_in_the_status() {
        let (worker, mut receiver, directory) = failing_metadata_worker(false);
        worker.synchronize(OutsideCoverage::Forget).await;
        // A corrupt row makes `load_snapshot` fail. The refresh after the save replaces the row.
        rusqlite::Connection::open(directory.path().join("cache.db"))
            .unwrap()
            .execute(
                "UPDATE events SET raw_json = 'not json' WHERE id = 'mock-review'",
                [],
            )
            .unwrap();
        let mut draft = EventDraft::new("work".into(), Clock::System.today());
        draft.id = Some("mock-review".into());
        draft.occurrence_id = Some("mock-review".into());
        draft.title = "Architecture review changed".into();
        let mut app = App::new(Config::default(), Snapshot::default());
        let command = app.dispatch(
            EventMutation::Update {
                event: draft,
                span: EventSpan::ThisEvent,
                recurrence_scope: None,
                alarms: AlarmMutation::Preserve,
                time_mutation: EventTimeMutation::Preserve,
            }
            .into(),
        );
        let WorkerCommand::MutateEvent { session, .. } = command else {
            panic!("an update command gets a session");
        };
        while receiver.try_recv().is_ok() {}
        worker.handle_command(command).await;
        let updates = std::iter::from_fn(|| receiver.try_recv().ok()).collect::<Vec<_>>();
        assert!(
            updates
                .iter()
                .any(|update| matches!(update, WorkerUpdate::MutationSucceeded { session: id, .. } if *id == session)),
            "{updates:?}"
        );
        for update in updates {
            app.apply_update(update);
        }
        let status = app.status().unwrap();
        assert!(
            status
                .text
                .starts_with("Event saved, but its old time slot stays stale until the next sync"),
            "{}",
            status.text
        );
        assert_eq!(status.kind, crate::app::StatusKind::Error);
    }
}
