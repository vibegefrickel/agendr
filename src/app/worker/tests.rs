use super::{event_change::refresh_mutation_effect, open_url::is_openable_link, *};
use crate::{
    app::{App, test_support::FIXED_DAY},
    backend::BackendError,
    config::Config,
    model::{AuthorizationStatus, Event, EventMutationTarget},
    range::{RangePriority, RangeReason},
};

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
    let has_late = |snapshot: &Snapshot| snapshot.events.iter().any(|event| event.id == late.id);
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
    // Two loaded segments with a one-day gap. The second segment shows that a FutureEvents
    // refresh covers the ranges after the occurrence and does not load the gap.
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
    /// The error of each calendar create, rename, color change and delete, if any.
    change_error: Option<fn() -> BackendError>,
    /// Fails the event reads, so that a range refresh fails.
    fail_events: bool,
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
            authorization: AuthorizationStatus::FullAccess,
            granted: AuthorizationStatus::FullAccess,
        }
    }

    /// Gives the configured error of a calendar change, if any.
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
    async fn events(
        &self,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        calendar_ids: &[String],
    ) -> Result<Vec<Event>, BackendError> {
        if self.fail_events {
            return Err(Self::failure("events"));
        }
        self.inner.events(start, end, calendar_ids).await
    }
    async fn fetch_events(
        &self,
        request: crate::model::FetchRequest,
        calendar_ids: &[String],
    ) -> Result<Vec<Event>, BackendError> {
        if self.fail_events {
            return Err(Self::failure("events"));
        }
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
fn fixed_now() -> DateTime<Utc> {
    use chrono::TimeZone as _;
    chrono_tz::Europe::Berlin
        .from_local_datetime(&FIXED_DAY.and_hms_opt(10, 0, 0).unwrap())
        .unwrap()
        .with_timezone(&Utc)
}

/// Builds a worker whose clock and mock data stand still on `FIXED_DAY`, so that an event
/// change test does not depend on the time of the run.
fn fixed_day_worker() -> (
    WorkerTask,
    mpsc::UnboundedReceiver<WorkerUpdate>,
    tempfile::TempDir,
) {
    let backend = FailingMetadataBackend {
        inner: crate::backend::MockBackend::seeded_at_in(&chrono_tz::Europe::Berlin, FIXED_DAY),
        ..FailingMetadataBackend::new(false)
    };
    let clock = Clock::Fixed(fixed_now().with_timezone(&chrono_tz::Europe::Berlin));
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
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let (updates, receiver) = mpsc::unbounded_channel();
    let worker = WorkerTask {
        backend: Arc::new(backend),
        cache,
        updates,
        clock,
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
        .handle_command(WorkerCommand::CreateCalendar(CreateCalendarRequest {
            title: "Created".into(),
            color: "#336699".into(),
            source_id: "mock-work".into(),
        }))
        .await;
    worker
        .handle_command(WorkerCommand::RenameCalendar(RenameCalendarRequest {
            calendar_id: "work".into(),
            title: "Renamed".into(),
        }))
        .await;
    worker
        .handle_command(WorkerCommand::SetCalendarColor(SetCalendarColorRequest {
            calendar_id: "work".into(),
            color: "#336699".into(),
        }))
        .await;
    worker
        .handle_command(WorkerCommand::DeleteCalendar(DeleteCalendarRequest {
            calendar_id: "calendar-delete-test".into(),
        }))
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
        "file:///agendr-test-missing/Invite.app",
        "file:///agendr-test-missing/x.command",
        "-agendr-test-missing",
        "javascript:alert(1)",
    ] {
        worker.open_url(url).await;
        assert_eq!(
            drain_errors(&mut receiver),
            ["Agendr opens only http, https and mailto links"],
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

/// Collects every update that the worker sent so far.
fn drain_updates(receiver: &mut mpsc::UnboundedReceiver<WorkerUpdate>) -> Vec<WorkerUpdate> {
    std::iter::from_fn(|| receiver.try_recv().ok()).collect()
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

#[tokio::test]
async fn the_sidebar_toggle_saves_the_choice_and_sends_the_new_snapshot() {
    let (worker, mut receiver, _directory) = failing_metadata_worker(false);
    worker.synchronize(OutsideCoverage::Forget).await;
    drain_updates(&mut receiver);
    let enabled = |snapshot: &Snapshot| {
        snapshot
            .calendars
            .iter()
            .map(|calendar| (calendar.id.clone(), calendar.enabled))
            .collect::<Vec<_>>()
    };
    let expected = |work: bool| {
        [
            ("work", work),
            ("calendar-delete-test", true),
            ("holidays", true),
            ("shared", true),
            ("personal", true),
        ]
        .map(|(id, enabled)| (id.to_owned(), enabled))
        .to_vec()
    };
    for work in [false, true] {
        worker
            .handle_command(WorkerCommand::SetCalendarEnabled("work".into(), work))
            .await;
        let updates = drain_updates(&mut receiver);
        let [WorkerUpdate::Snapshot(snapshot)] = updates.as_slice() else {
            panic!(
                "the toggle must send one snapshot: {:?}",
                describe(&updates)
            );
        };
        assert_eq!(enabled(snapshot), expected(work));
        assert_eq!(
            enabled(&worker.cache.load_snapshot().unwrap()),
            expected(work)
        );
    }
}

#[tokio::test]
async fn the_sidebar_toggle_reports_a_cache_error_and_sends_no_snapshot() {
    let (worker, mut receiver, directory) = failing_metadata_worker(false);
    drop_cache_table(&directory, "calendars");
    worker
        .handle_command(WorkerCommand::SetCalendarEnabled("work".into(), false))
        .await;
    assert_eq!(
        describe(&drain_updates(&mut receiver)),
        ["Error(\"no such table: calendars\")"]
    );
}

#[tokio::test]
async fn a_calendar_change_sends_its_result_and_then_the_reloaded_calendar_list() {
    let (worker, mut receiver, _directory) = failing_metadata_worker(false);
    worker
        .handle_command(WorkerCommand::RenameCalendar(RenameCalendarRequest {
            calendar_id: "work".into(),
            title: "Office".into(),
        }))
        .await;
    let updates = drain_updates(&mut receiver);
    let [
        WorkerUpdate::CalendarSaving,
        WorkerUpdate::CalendarRenameSucceeded(renamed),
        WorkerUpdate::Snapshot(snapshot),
    ] = updates.as_slice()
    else {
        panic!("{:?}", describe(&updates));
    };
    assert_eq!(
        (renamed.id.as_str(), renamed.title.as_str()),
        ("work", "Office")
    );
    assert_eq!(
        snapshot
            .calendars
            .iter()
            .find(|calendar| calendar.id == "work")
            .map(|calendar| calendar.title.as_str()),
        Some("Office")
    );
}

#[tokio::test]
async fn a_failed_calendar_change_sends_the_calendar_error_of_the_manager() {
    let cases: [(fn() -> BackendError, CalendarError); 4] = [
        (
            || BackendError::Calendar(CalendarError::ReadOnly),
            CalendarError::ReadOnly,
        ),
        (
            || BackendError::PermissionDenied,
            CalendarError::PermissionDenied,
        ),
        (
            || BackendError::Unsupported("color".into()),
            CalendarError::Unsupported,
        ),
        (|| BackendError::HelperExited, CalendarError::Internal),
    ];
    for (error, expected) in cases {
        let (worker, mut receiver, _directory) = worker_on(FailingMetadataBackend {
            change_error: Some(error),
            ..FailingMetadataBackend::new(false)
        });
        worker
            .handle_command(WorkerCommand::CreateCalendar(CreateCalendarRequest {
                title: "Created".into(),
                color: "#336699".into(),
                source_id: "mock-work".into(),
            }))
            .await;
        worker
            .handle_command(WorkerCommand::RenameCalendar(RenameCalendarRequest {
                calendar_id: "work".into(),
                title: "Renamed".into(),
            }))
            .await;
        worker
            .handle_command(WorkerCommand::SetCalendarColor(SetCalendarColorRequest {
                calendar_id: "work".into(),
                color: "#336699".into(),
            }))
            .await;
        worker
            .handle_command(WorkerCommand::DeleteCalendar(DeleteCalendarRequest {
                calendar_id: "calendar-delete-test".into(),
            }))
            .await;
        // The delete sends no saving state, because the UI shows its own deleting state.
        assert_eq!(
            describe(&drain_updates(&mut receiver)),
            [
                "CalendarSaving".to_owned(),
                format!("CalendarCreateFailed({expected:?})"),
                "CalendarSaving".to_owned(),
                format!("CalendarRenameFailed({expected:?})"),
                "CalendarSaving".to_owned(),
                format!("CalendarColorFailed({expected:?})"),
                format!("CalendarDeleteFailed({expected:?})"),
            ]
        );
    }
}

#[tokio::test]
async fn a_calendar_change_with_an_unwritable_cache_names_the_local_refresh() {
    let (worker, mut receiver, directory) = failing_metadata_worker(false);
    drop_cache_table(&directory, "calendars");
    worker
        .handle_command(WorkerCommand::RenameCalendar(RenameCalendarRequest {
            calendar_id: "work".into(),
            title: "Office".into(),
        }))
        .await;
    let updates = drain_updates(&mut receiver);
    let [
        WorkerUpdate::CalendarSaving,
        WorkerUpdate::CalendarRenameSucceeded(renamed),
        WorkerUpdate::Error(_),
    ] = updates.as_slice()
    else {
        panic!("{:?}", describe(&updates));
    };
    assert_eq!(
        (renamed.id.as_str(), renamed.title.as_str()),
        ("work", "Office")
    );
    assert_eq!(
        describe(&updates[2..]),
        [
            "Error(\"Calendar renamed, but local metadata refresh failed: no such table: calendars\")"
        ]
    );
}

#[tokio::test]
async fn the_open_url_command_refuses_a_link_without_a_web_or_mail_scheme() {
    let (worker, mut receiver, _directory) = failing_metadata_worker(false);
    worker
        .handle_command(WorkerCommand::OpenUrl("ftp://example.com/agenda".into()))
        .await;
    assert_eq!(
        describe(&drain_updates(&mut receiver)),
        ["Error(\"Agendr opens only http, https and mailto links\")"]
    );
}

#[test]
fn the_link_check_reads_only_the_scheme_before_the_first_colon() {
    let checks = [
        ("https://example.com:8443/room", true),
        ("Mailto:team@example.com", true),
        ("http:", true),
        ("https", false),
        ("example.com/https:", false),
        ("httpx://example.com", false),
        ("", false),
    ]
    .map(|(url, _)| (url, is_openable_link(url)));
    assert_eq!(
        checks,
        [
            ("https://example.com:8443/room", true),
            ("Mailto:team@example.com", true),
            ("http:", true),
            ("https", false),
            ("example.com/https:", false),
            ("httpx://example.com", false),
            ("", false),
        ]
    );
}

/// Gives a timed draft in the work calendar, two hours after the fixed instant.
fn new_draft(title: &str) -> EventDraft {
    let mut draft = EventDraft::new("work".into(), FIXED_DAY);
    title.clone_into(&mut draft.title);
    let start = fixed_now() + Duration::hours(2);
    draft.time = crate::model::EventTimeInput::Timed {
        start,
        end: start + Duration::hours(1),
    };
    draft
}

#[tokio::test]
async fn a_create_sends_the_new_event_and_the_refreshed_range_with_its_session() {
    let (worker, mut receiver, _directory) = fixed_day_worker();
    let draft = new_draft("Planning poker");
    let interval = draft.time.as_timed_range().unwrap();
    worker
        .handle_command(WorkerCommand::MutateEvent {
            session: 3,
            mutation: Box::new(EventMutation::Create { event: draft }),
        })
        .await;
    let updates = drain_updates(&mut receiver);
    let [
        WorkerUpdate::MutationSaving { session: 3 },
        WorkerUpdate::MutationSucceeded {
            session: 3,
            effect:
                MutationEffect::Created {
                    event_id,
                    interval: created,
                },
        },
        WorkerUpdate::Snapshot(snapshot),
    ] = updates.as_slice()
    else {
        panic!("{:?}", describe(&updates));
    };
    assert_eq!(*created, interval);
    let stored = snapshot
        .events
        .iter()
        .find(|event| event.id == *event_id)
        .expect("the refresh must load the new event");
    assert_eq!(stored.title, "Planning poker");
}

#[tokio::test]
async fn a_failed_create_or_update_sends_the_backend_error_with_its_session() {
    let (worker, mut receiver, _directory) = fixed_day_worker();
    worker
        .handle_command(WorkerCommand::MutateEvent {
            session: 4,
            mutation: Box::new(EventMutation::Create {
                event: new_draft(" "),
            }),
        })
        .await;
    worker
        .handle_command(WorkerCommand::MutateEvent {
            session: 5,
            mutation: Box::new(EventMutation::Update {
                event: new_draft("Without identity"),
                span: EventSpan::ThisEvent,
                recurrence_scope: None,
                alarms: AlarmMutation::Preserve,
                time_mutation: EventTimeMutation::Preserve,
            }),
        })
        .await;
    assert_eq!(
        describe(&drain_updates(&mut receiver)),
        [
            "MutationSaving { session: 4 }",
            "MutationFailed { session: 4, error: \"Unable to save event: invalid calendar data: \
             title is required\" }",
            "MutationSaving { session: 5 }",
            "MutationFailed { session: 5, error: \"Unable to save event: invalid calendar data: \
             event id is required\" }",
        ]
    );
}

/// Gives an update of the cached `event` to the new time `start` and one hour.
fn moved_update(event: &Event, start: DateTime<Utc>, occurrence: bool) -> EventMutation {
    let mut draft = new_draft(&event.title);
    draft.id.clone_from(&event.provider_id);
    draft.occurrence_id = occurrence.then(|| event.id.clone());
    draft.time = crate::model::EventTimeInput::Timed {
        start,
        end: start + Duration::hours(1),
    };
    EventMutation::Update {
        event: draft,
        span: EventSpan::ThisEvent,
        recurrence_scope: Some(RecurrenceMutationScope::ThisEvent),
        alarms: AlarmMutation::Preserve,
        time_mutation: EventTimeMutation::ReplaceLegacy,
    }
}

#[tokio::test]
async fn an_update_names_the_cached_slot_that_the_event_leaves_and_its_new_slot() {
    let (worker, mut receiver, _directory) = fixed_day_worker();
    worker.synchronize(OutsideCoverage::Forget).await;
    let review = cached_event(&worker, "mock-review");
    for (session, occurrence, before) in [
        (6, true, (review.start, review.end)),
        // Without an occurrence, the worker knows no old slot and refreshes the new one.
        (
            7,
            false,
            (
                review.start + Duration::hours(3),
                review.end + Duration::hours(3),
            ),
        ),
    ] {
        let start = review.start + Duration::hours(if occurrence { 2 } else { 3 });
        drain_updates(&mut receiver);
        worker
            .mutate_event(session, moved_update(&review, start, occurrence))
            .await;
        let updates = drain_updates(&mut receiver);
        let Some(WorkerUpdate::MutationSucceeded { effect, .. }) = updates.get(1) else {
            panic!("{:?}", describe(&updates));
        };
        assert_eq!(
            effect,
            &MutationEffect::Updated {
                event_id: "mock-review".into(),
                before_interval: before,
                after_interval: (start, start + Duration::hours(1)),
                recurrence_scope: Some(RecurrenceMutationScope::ThisEvent),
            }
        );
        assert_eq!(
            describe(&updates[..1]),
            [format!("MutationSaving {{ session: {session} }}")]
        );
        // The worker refreshes the old and the new slot, one snapshot each. Both show the
        // event at its new time.
        let refreshed = updates[2..]
            .iter()
            .map(|update| match update {
                WorkerUpdate::Snapshot(snapshot) => snapshot
                    .events
                    .iter()
                    .find(|event| event.id == "mock-review")
                    .map(|event| event.start),
                _ => panic!("{:?}", describe(&updates)),
            })
            .collect::<Vec<_>>();
        assert_eq!(refreshed, [Some(start), Some(start)]);
        assert_eq!(cached_event(&worker, "mock-review").start, start);
    }
}

#[tokio::test]
async fn a_delete_resolves_the_target_from_the_cache_and_refreshes_the_slot_it_leaves() {
    let (worker, mut receiver, _directory) = fixed_day_worker();
    worker.synchronize(OutsideCoverage::Forget).await;
    let review = cached_event(&worker, "mock-review");
    drain_updates(&mut receiver);
    worker
        .handle_command(WorkerCommand::MutateEvent {
            session: 8,
            mutation: Box::new(EventMutation::Delete {
                event_id: "mock-review".into(),
                span: EventSpan::ThisEvent,
                recurrence_scope: None,
            }),
        })
        .await;
    let updates = drain_updates(&mut receiver);
    let [
        WorkerUpdate::MutationSaving { session: 8 },
        WorkerUpdate::MutationSucceeded { session: 8, effect },
        WorkerUpdate::Snapshot(snapshot),
    ] = updates.as_slice()
    else {
        panic!("{:?}", describe(&updates));
    };
    assert_eq!(
        effect,
        &MutationEffect::Deleted {
            event_id: "mock-review".into(),
            interval: (review.start, review.end),
            recurrence_scope: None,
        }
    );
    assert!(
        snapshot
            .events
            .iter()
            .all(|event| event.id != "mock-review")
    );
    assert!(
        worker
            .cache
            .load_snapshot()
            .unwrap()
            .events
            .iter()
            .all(|event| event.id != "mock-review")
    );
}

#[tokio::test]
async fn a_delete_without_a_provider_target_or_with_a_provider_error_fails() {
    let (worker, mut receiver, _directory) = fixed_day_worker();
    worker.synchronize(OutsideCoverage::Forget).await;
    let review = cached_event(&worker, "mock-review");
    let mut local_only = review.clone();
    "local-only".clone_into(&mut local_only.id);
    local_only.provider_id = None;
    let mut ghost = review.clone();
    "ghost".clone_into(&mut ghost.id);
    ghost.provider_id = Some("ghost-provider".into());
    worker
        .cache
        .replace_events(
            review.start,
            review.end,
            &[review.clone(), local_only, ghost],
        )
        .unwrap();
    drain_updates(&mut receiver);
    for (session, id) in [(9, "missing"), (10, "local-only"), (11, "ghost")] {
        worker
            .delete_event(session, id.into(), EventSpan::ThisEvent, None)
            .await;
    }
    let identity = "Unable to delete event: invalid calendar data: event provider identity is \
                    unavailable; refresh before deleting";
    assert_eq!(
        describe(&drain_updates(&mut receiver)),
        [
            "MutationSaving { session: 9 }".to_owned(),
            format!("MutationFailed {{ session: 9, error: {identity:?} }}"),
            "MutationSaving { session: 10 }".to_owned(),
            format!("MutationFailed {{ session: 10, error: {identity:?} }}"),
            "MutationSaving { session: 11 }".to_owned(),
            "MutationFailed { session: 11, error: \"Unable to delete event: calendar item was not \
             found: ghost-provider\" }"
                .to_owned(),
        ]
    );
}

/// Gives a cache with two loaded segments from `start`: four days, a one-day gap and one day.
fn cache_with_two_segments(start: DateTime<Utc>) -> (Cache, tempfile::TempDir) {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    cache
        .replace_events(start, start + Duration::days(4), &[])
        .unwrap();
    cache
        .replace_events(start + Duration::days(5), start + Duration::days(6), &[])
        .unwrap();
    (cache, directory)
}

/// Gives the loaded ranges of `cache` as pairs.
fn loaded_ranges(cache: &Cache, from: DateTime<Utc>) -> Vec<Interval> {
    cache
        .fetched_ranges_from(from)
        .unwrap()
        .into_iter()
        .map(|range| (range.start, range.end))
        .collect()
}

#[tokio::test]
async fn a_future_events_delete_refreshes_the_loaded_ranges_without_a_margin() {
    // The mock holds no event in 2030, so each refresh loads an empty range.
    let start: DateTime<Utc> = "2030-01-07T00:00:00Z".parse().unwrap();
    let backend: Arc<dyn CalendarBackend> = Arc::new(crate::backend::MockBackend::seeded());
    // The deleted occurrence ends 11 hours before the gap. A 24-hour margin reaches into it.
    let interval = (
        start + Duration::days(3) + Duration::hours(12),
        start + Duration::days(3) + Duration::hours(13),
    );
    // The cache still holds the deleted occurrence. Each refresh must remove it.
    let mut stale = event_in_three_years(&crate::backend::MockBackend::seeded()).await;
    "deleted".clone_into(&mut stale.id);
    (stale.start, stale.end) = interval;
    for (scope, expected) in [
        (
            Some(RecurrenceMutationScope::FutureEvents),
            vec![
                (start, start + Duration::days(4)),
                (start + Duration::days(5), start + Duration::days(6)),
            ],
        ),
        (
            Some(RecurrenceMutationScope::ThisEvent),
            vec![
                (start, interval.1 + Duration::hours(24)),
                (start + Duration::days(5), start + Duration::days(6)),
            ],
        ),
    ] {
        let (cache, _directory) = cache_with_two_segments(start);
        cache
            .replace_events(
                start,
                start + Duration::days(4),
                std::slice::from_ref(&stale),
            )
            .unwrap();
        let (updates, mut receiver) = mpsc::unbounded_channel();
        let effect = MutationEffect::Deleted {
            event_id: "deleted".into(),
            interval,
            recurrence_scope: scope,
        };
        refresh_mutation_effect(&backend, &cache, &updates, &effect).await;
        assert_eq!(
            loaded_ranges(&cache, start - Duration::days(10)),
            expected,
            "{scope:?}"
        );
        let refreshes = if scope == Some(RecurrenceMutationScope::FutureEvents) {
            2
        } else {
            1
        };
        assert_eq!(
            describe(&drain_updates(&mut receiver)),
            vec!["Snapshot([])"; refreshes],
            "{scope:?}"
        );
    }
}

#[tokio::test]
async fn a_future_events_refresh_without_readable_coverage_reports_it_and_loads_nothing() {
    let start: DateTime<Utc> = "2026-09-10T00:00:00Z".parse().unwrap();
    let backend: Arc<dyn CalendarBackend> = Arc::new(crate::backend::MockBackend::seeded());
    let (cache, directory) = cache_with_two_segments(start);
    drop_cache_table(&directory, "fetched_ranges");
    let (updates, mut receiver) = mpsc::unbounded_channel();
    let effect = MutationEffect::Deleted {
        event_id: "deleted".into(),
        interval: (start, start + Duration::hours(1)),
        recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
    };
    refresh_mutation_effect(&backend, &cache, &updates, &effect).await;
    assert_eq!(
        describe(&drain_updates(&mut receiver)),
        [
            "Error(\"Event saved, but reading loaded future coverage failed: no such table: \
          fetched_ranges\")"
        ]
    );
}

#[tokio::test]
async fn a_failed_range_refresh_after_a_save_reports_each_interval() {
    let start: DateTime<Utc> = "2026-09-10T08:00:00Z".parse().unwrap();
    let backend: Arc<dyn CalendarBackend> = Arc::new(FailingMetadataBackend {
        fail_events: true,
        ..FailingMetadataBackend::new(false)
    });
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let (updates, mut receiver) = mpsc::unbounded_channel();
    let effect = MutationEffect::Updated {
        event_id: "moved".into(),
        before_interval: (start, start + Duration::hours(1)),
        after_interval: (
            start + Duration::days(2),
            start + Duration::days(2) + Duration::hours(1),
        ),
        recurrence_scope: None,
    };
    refresh_mutation_effect(&backend, &cache, &updates, &effect).await;
    let error = "Error(\"Event saved, but refreshing its range failed: calendar service is \
                 unavailable: events test failure\")";
    assert_eq!(describe(&drain_updates(&mut receiver)), [error, error]);
}

#[tokio::test]
async fn a_future_events_delete_without_later_coverage_refreshes_its_slot_with_the_margin() {
    let start: DateTime<Utc> = "2030-01-07T00:00:00Z".parse().unwrap();
    let backend: Arc<dyn CalendarBackend> = Arc::new(crate::backend::MockBackend::seeded());
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let (updates, mut receiver) = mpsc::unbounded_channel();
    let effect = MutationEffect::Deleted {
        event_id: "deleted".into(),
        interval: (start, start + Duration::hours(1)),
        recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
    };
    refresh_mutation_effect(&backend, &cache, &updates, &effect).await;
    assert_eq!(
        loaded_ranges(&cache, start - Duration::days(10)),
        [(start - Duration::hours(24), start + Duration::hours(25))]
    );
    assert_eq!(describe(&drain_updates(&mut receiver)), ["Snapshot([])"]);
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

#[tokio::test]
async fn a_refresh_without_an_answer_asks_for_access_and_loads_after_a_grant() {
    let (updates, stored) = authorization_updates(
        AuthorizationStatus::NotDetermined,
        AuthorizationStatus::FullAccess,
    )
    .await;
    assert_eq!(stored, AuthorizationStatus::FullAccess);
    assert_eq!(updates[0], "Syncing(true)");
    assert_eq!(
        updates[1],
        "Status(\"Agendr requires access to macOS calendars.\")"
    );
    assert!(
        updates.iter().any(|update| update.starts_with("Snapshot(")),
        "{updates:?}"
    );
    // The test backend always fails the capabilities and the sources. Only that metadata error may appear.
    let errors: Vec<_> = updates
        .iter()
        .filter(|update| update.starts_with("Error("))
        .collect();
    assert!(
        errors
            .iter()
            .all(|error| error.starts_with("Error(\"Could not load calendar metadata")),
        "{updates:?}"
    );
}

#[tokio::test]
async fn a_refresh_reports_the_text_of_each_refused_authorization() {
    let cases = [
        (
            AuthorizationStatus::Denied,
            AuthorizationStatus::Denied,
            "Calendar access denied. Enable it in System Settings → Privacy & Security → \
             Calendars.",
        ),
        (
            AuthorizationStatus::Restricted,
            AuthorizationStatus::Denied,
            "Calendar access is restricted by macOS policy.",
        ),
        (
            AuthorizationStatus::WriteOnly,
            AuthorizationStatus::Denied,
            "Full Calendar access is required to browse events.",
        ),
        (
            AuthorizationStatus::NotDetermined,
            AuthorizationStatus::NotDetermined,
            "Calendar access is not available.",
        ),
        (
            AuthorizationStatus::NotDetermined,
            AuthorizationStatus::Denied,
            "Calendar access denied. Enable it in System Settings → Privacy & Security → \
             Calendars.",
        ),
    ];
    for (authorization, granted, text) in cases {
        let (updates, stored) = authorization_updates(authorization, granted).await;
        let case = format!("{authorization:?} {granted:?}");
        let error = format!("Error({text:?})");
        assert_eq!(
            updates.last().map(String::as_str),
            Some("Syncing(false)"),
            "{case}"
        );
        assert_eq!(
            updates
                .iter()
                .filter(|update| update.starts_with("Error("))
                .collect::<Vec<_>>(),
            [&error],
            "{case}"
        );
        assert!(
            !updates.iter().any(|update| update.starts_with("Snapshot(")),
            "{case}"
        );
        let expected = if authorization == AuthorizationStatus::NotDetermined {
            granted
        } else {
            authorization
        };
        assert_eq!(stored, expected, "{case}");
    }
}

#[tokio::test]
async fn a_failed_visible_range_sends_range_failed_with_the_backend_error() {
    let backend: Arc<dyn CalendarBackend> = Arc::new(FailingMetadataBackend {
        fail_events: true,
        ..FailingMetadataBackend::new(false)
    });
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let (updates, mut receiver) = mpsc::unbounded_channel();
    let start: DateTime<Utc> = "2026-09-10T08:00:00Z".parse().unwrap();
    let request = RangeRequest {
        id: 7,
        start,
        end: start + Duration::days(1),
        all_day_range: None,
        reason: RangeReason::VisibleDay,
        priority: RangePriority::Interactive,
    };
    for force_refresh in [false, true] {
        load_visible_range(&backend, &cache, &updates, request, force_refresh).await;
        assert_eq!(
            describe(&drain_updates(&mut receiver)),
            [
                "RangeStarted(7)".to_owned(),
                "RangeFailed(7, \"Could not load requested range: calendar service is \
                 unavailable: events test failure\")"
                    .to_owned(),
            ],
            "force_refresh {force_refresh}"
        );
    }
}
