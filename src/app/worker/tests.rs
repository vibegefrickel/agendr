use super::{event_change::refresh_mutation_effect, open_url::is_openable_link, *};
use crate::{
    app::App,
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

/// Builds a worker on a temporary cache. The directory must outlive the worker.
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
