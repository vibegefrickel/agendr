use super::{event_change::refresh_mutation_effect, *};
use crate::model::local_time;
use crate::test_time::EventsInRange as _;
use crate::test_time::berlin;
use crate::{
    app::{App, test_support::FIXED_DAY},
    backend::BackendError,
    config::Config,
    model::{AuthorizationStatus, Event, EventMutationTarget},
};
use jiff::{SignedDuration, Timestamp, ToSpan as _};
use tuilibr::programs::is_openable_link;

mod calendar;
mod event_change;
mod open_url;
mod sync;

/// Opens a cache in a new temporary directory. The directory must outlive the cache.
fn temp_cache() -> (Cache, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    (cache, directory)
}

/// Wraps the mock and fails the calendar metadata calls of the worker.
struct FailingMetadataBackend {
    inner: crate::backend::MockBackend,
    fail_calendars: bool,
    /// The error of each calendar create, rename, color change and delete, and of each event
    /// create. `None` is success.
    change_error: Option<fn() -> BackendError>,
    /// Fails the event reads, so that a range refresh fails.
    fail_events: bool,
    /// Fails the event reads of a range that starts before this instant.
    fail_events_before: Option<Timestamp>,
    /// The state that `authorization_status` reports.
    authorization: AuthorizationStatus,
    /// The state that `request_access` reports.
    granted: AuthorizationStatus,
}

impl FailingMetadataBackend {
    /// Gives a backend that fails the capabilities, the sources and, with `fail_calendars`, the
    /// calendar list.
    fn new(fail_calendars: bool) -> Self {
        Self {
            inner: crate::backend::MockBackend::seeded(),
            fail_calendars,
            change_error: None,
            fail_events: false,
            fail_events_before: None,
            authorization: AuthorizationStatus::FullAccess,
            granted: AuthorizationStatus::FullAccess,
        }
    }

    /// Gives the configured error of a calendar change, or `Ok` without one.
    fn change_failure(&self) -> Result<(), BackendError> {
        self.change_error.map_or(Ok(()), |error| Err(error()))
    }

    fn failure(name: &str) -> BackendError {
        BackendError::Unavailable(format!("{name} test failure"))
    }
}

#[async_trait::async_trait]
impl CalendarBackend for FailingMetadataBackend {
    async fn authorization_status(&self) -> Result<AuthorizationStatus, BackendError> {
        Ok(self.authorization)
    }
    async fn request_access(&self) -> Result<AuthorizationStatus, BackendError> {
        Ok(self.granted)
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
        self.change_failure()?;
        self.inner.create_calendar(request).await
    }
    async fn rename_calendar(
        &self,
        request: RenameCalendarRequest,
    ) -> Result<crate::model::RenameCalendarResponse, BackendError> {
        self.change_failure()?;
        self.inner.rename_calendar(request).await
    }
    async fn set_calendar_color(
        &self,
        request: SetCalendarColorRequest,
    ) -> Result<crate::model::SetCalendarColorResponse, BackendError> {
        self.change_failure()?;
        self.inner.set_calendar_color(request).await
    }
    async fn delete_calendar(
        &self,
        request: DeleteCalendarRequest,
    ) -> Result<DeleteCalendarResponse, BackendError> {
        self.change_failure()?;
        self.inner.delete_calendar(request).await
    }
    async fn fetch_events(
        &self,
        request: crate::model::FetchRequest,
        calendar_ids: &[String],
    ) -> Result<Vec<Event>, BackendError> {
        let start = request.instant_range.start;
        if self.fail_events || self.fail_events_before.is_some_and(|limit| start < limit) {
            return Err(Self::failure("events"));
        }
        self.inner.fetch_events(request, calendar_ids).await
    }
    async fn create_event(&self, event: EventDraft) -> Result<Event, BackendError> {
        self.change_failure()?;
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
    fn subscribe_changes(&self) -> tokio::sync::broadcast::Receiver<()> {
        self.inner.subscribe_changes()
    }
    fn subscribe_backend_state(&self) -> tokio::sync::broadcast::Receiver<BackendState> {
        self.inner.subscribe_backend_state()
    }
}

/// Builds a worker on a temporary cache. The directory must outlive the worker.
fn failing_metadata_worker(
    fail_calendars: bool,
) -> (
    WorkerTask,
    mpsc::UnboundedReceiver<WorkerUpdate>,
    tempfile::TempDir,
) {
    worker_on(FailingMetadataBackend::new(fail_calendars))
}

/// Builds a worker on `backend` and a temporary cache. The directory must outlive the worker.
fn worker_on(
    backend: FailingMetadataBackend,
) -> (
    WorkerTask,
    mpsc::UnboundedReceiver<WorkerUpdate>,
    tempfile::TempDir,
) {
    worker_at(backend, Clock::System)
}

/// The instant of the fixed-day worker: 10:00 in Berlin on `FIXED_DAY`.
fn fixed_now() -> Timestamp {
    local_time::resolve(&berlin(), FIXED_DAY.at(10, 0, 0, 0))
        .single()
        .unwrap()
        .timestamp()
}

/// Builds a worker whose clock and mock data stand still on `FIXED_DAY`. An event change test
/// then does not depend on the time of the run.
fn fixed_day_worker() -> (
    WorkerTask,
    mpsc::UnboundedReceiver<WorkerUpdate>,
    tempfile::TempDir,
) {
    let backend = FailingMetadataBackend {
        inner: crate::backend::MockBackend::seeded_at_in(&berlin(), FIXED_DAY),
        ..FailingMetadataBackend::new(false)
    };
    let clock = Clock::Fixed(fixed_now().to_zoned_datetime(berlin()));
    worker_at(backend, clock)
}

/// Builds a worker on `backend` with `clock` and a temporary cache.
fn worker_at(
    backend: FailingMetadataBackend,
    clock: Clock,
) -> (
    WorkerTask,
    mpsc::UnboundedReceiver<WorkerUpdate>,
    tempfile::TempDir,
) {
    let (cache, directory) = temp_cache();
    let (updates, receiver) = mpsc::unbounded_channel();
    let worker = WorkerTask {
        backend: Arc::new(backend),
        cache,
        updates,
        clock,
        cache_past_days: 1,
        cache_future_days: 1,
        visible_range: Mutex::default(),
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

/// Gives the updates as text. A snapshot gives only its event IDs, because the tests read the
/// snapshot content separately.
fn describe(updates: &[WorkerUpdate]) -> Vec<String> {
    updates
        .iter()
        .map(|update| match update {
            WorkerUpdate::Snapshot(snapshot) => format!(
                "Snapshot({:?})",
                snapshot
                    .events
                    .iter()
                    .map(|event| event.id.as_str())
                    .collect::<Vec<_>>()
            ),
            other => format!("{other:?}"),
        })
        .collect()
}

/// Drops `table` through a second connection, so that the next cache access fails.
fn drop_cache_table(directory: &tempfile::TempDir, table: &str) {
    rusqlite::Connection::open(directory.path().join("cache.db"))
        .unwrap()
        .execute_batch(&format!("DROP TABLE {table};"))
        .unwrap();
}

/// Gives the event of the worker cache with `id`.
fn cached_event(worker: &WorkerTask, id: &str) -> Event {
    worker
        .cache
        .load_snapshot()
        .unwrap()
        .events
        .into_iter()
        .find(|event| event.id == id)
        .unwrap()
}

/// Collects every update that the worker sent so far.
fn drain_updates(receiver: &mut mpsc::UnboundedReceiver<WorkerUpdate>) -> Vec<WorkerUpdate> {
    std::iter::from_fn(|| receiver.try_recv().ok()).collect()
}

/// Runs one window refresh on a backend with the given authorization states. Gives the
/// updates as text and the state that the cache stored.
async fn authorization_updates(
    authorization: AuthorizationStatus,
    granted: AuthorizationStatus,
) -> (Vec<String>, AuthorizationStatus) {
    let (worker, mut receiver, _directory) = worker_on(FailingMetadataBackend {
        authorization,
        granted,
        ..FailingMetadataBackend::new(false)
    });
    worker.synchronize(OutsideCoverage::Forget).await;
    let stored = worker.cache.load_snapshot().unwrap().authorization;
    (describe(&drain_updates(&mut receiver)), stored)
}

/// Gives a timed draft in the work calendar, two hours after the fixed instant.
fn new_draft(title: &str) -> EventDraft {
    let mut draft = EventDraft::new_fixed("work".into(), FIXED_DAY);
    title.clone_into(&mut draft.title);
    let start = fixed_now() + SignedDuration::from_hours(2);
    draft.time = crate::model::EventTimeInput::Timed {
        start,
        end: start + SignedDuration::from_hours(1),
    };
    draft
}

/// A timed mock event three years from now, far outside a one-day cache window.
async fn event_in_three_years(backend: &crate::backend::MockBackend) -> Event {
    let mut event = backend
        .events(
            Timestamp::now() - SignedDuration::from_hours(24),
            Timestamp::now() + SignedDuration::from_hours(24),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| !event.all_day)
        .unwrap();
    "three-years-ahead".clone_into(&mut event.id);
    event.start = Timestamp::now() + SignedDuration::from_hours(24 * (3 * 365));
    event.end = event.start + SignedDuration::from_hours(1);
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

/// Sends `commands` to a new worker on the fixed day and closes the command sender at once.
/// Waits until the worker ends and gives its updates and its backend.
async fn run_until_shutdown(
    commands: Vec<WorkerCommand>,
) -> (Vec<WorkerUpdate>, Arc<crate::backend::MockBackend>) {
    let backend = Arc::new(crate::backend::MockBackend::seeded_at_in(
        &berlin(),
        FIXED_DAY,
    ));
    let (cache, _directory) = temp_cache();
    let (sender, mut updates, worker) = spawn_worker(
        Arc::<crate::backend::MockBackend>::clone(&backend),
        cache,
        Clock::Fixed(fixed_now().to_zoned_datetime(berlin())),
        3600,
        1,
        1,
    );
    // The test runtime has one thread, so the worker sees each command only after the sends.
    for command in commands {
        sender.send_or_drop(command);
    }
    drop(sender);
    tokio::time::timeout(std::time::Duration::from_secs(10), worker)
        .await
        .expect("the worker must end after the UI drops the command sender")
        .unwrap();
    (drain_updates(&mut updates), backend)
}
