use super::berlin;
use super::{day_and_provider, diagnostic_cache, three_day_provider};
use crate::cli::debug_events::local_layers::{
    TimelineRectangle, print_local_layers, print_timeline_rectangles,
};
use crate::cli::debug_events::provider_layers::{
    print_provider_identities, print_provider_layers, refresh_provider_range,
};
use crate::cli::debug_events::{day_range_in, run_debug_events};
use agendr::{
    app::Clock,
    backend::{BackendError, BackendState, CalendarBackend, MockBackend, OfflineBackend},
    cache::Cache,
    config::Config,
    hit_test::ScreenRect,
    model::{
        AlarmMutation, AuthorizationStatus, CalendarCapabilities, CalendarInfo, CalendarSource,
        CreateCalendarRequest, CreateCalendarResponse, DeleteCalendarRequest,
        DeleteCalendarResponse, Event as CalendarEvent, EventDraft, EventMutationTarget, EventSpan,
        EventTimeMutation, InvitationResponse, RenameCalendarRequest, RenameCalendarResponse,
        SetCalendarColorRequest, SetCalendarColorResponse,
    },
};
use async_trait::async_trait;
use jiff::{SignedDuration, Timestamp};
use std::{io, sync::Arc};
use tokio::sync::broadcast;

/// A mock backend whose event queries fail, so that the calendar list works and the fetch does not.
struct FailingEventsBackend(MockBackend);

#[async_trait]
impl CalendarBackend for FailingEventsBackend {
    async fn authorization_status(&self) -> Result<AuthorizationStatus, BackendError> {
        self.0.authorization_status().await
    }
    async fn request_access(&self) -> Result<AuthorizationStatus, BackendError> {
        self.0.request_access().await
    }
    async fn calendars(&self) -> Result<Vec<CalendarInfo>, BackendError> {
        self.0.calendars().await
    }
    async fn calendar_capabilities(&self) -> Result<CalendarCapabilities, BackendError> {
        self.0.calendar_capabilities().await
    }
    async fn calendar_sources(&self) -> Result<Vec<CalendarSource>, BackendError> {
        self.0.calendar_sources().await
    }
    async fn create_calendar(
        &self,
        request: CreateCalendarRequest,
    ) -> Result<CreateCalendarResponse, BackendError> {
        self.0.create_calendar(request).await
    }
    async fn rename_calendar(
        &self,
        request: RenameCalendarRequest,
    ) -> Result<RenameCalendarResponse, BackendError> {
        self.0.rename_calendar(request).await
    }
    async fn set_calendar_color(
        &self,
        request: SetCalendarColorRequest,
    ) -> Result<SetCalendarColorResponse, BackendError> {
        self.0.set_calendar_color(request).await
    }
    async fn delete_calendar(
        &self,
        request: DeleteCalendarRequest,
    ) -> Result<DeleteCalendarResponse, BackendError> {
        self.0.delete_calendar(request).await
    }
    async fn events(
        &self,
        _start: Timestamp,
        _end: Timestamp,
        _calendar_ids: &[String],
    ) -> Result<Vec<CalendarEvent>, BackendError> {
        Err(BackendError::Unavailable("fetch failed".into()))
    }
    async fn create_event(&self, event: EventDraft) -> Result<CalendarEvent, BackendError> {
        self.0.create_event(event).await
    }
    async fn update_event(
        &self,
        event: EventDraft,
        span: EventSpan,
        alarms: AlarmMutation,
        time_mutation: EventTimeMutation,
    ) -> Result<CalendarEvent, BackendError> {
        self.0
            .update_event(event, span, alarms, time_mutation)
            .await
    }
    async fn delete_event(
        &self,
        target: EventMutationTarget,
        span: EventSpan,
    ) -> Result<(), BackendError> {
        self.0.delete_event(target, span).await
    }
    async fn respond_to_invitation(
        &self,
        id: &str,
        response: InvitationResponse,
    ) -> Result<(), BackendError> {
        self.0.respond_to_invitation(id, response).await
    }
    fn subscribe_changes(&self) -> broadcast::Receiver<()> {
        self.0.subscribe_changes()
    }
    fn subscribe_backend_state(&self) -> broadcast::Receiver<BackendState> {
        self.0.subscribe_backend_state()
    }
}

/// A writer that fails the write with the index `failing_write` and accepts all other writes.
struct LimitedWriter {
    failing_write: usize,
    writes: usize,
}

impl LimitedWriter {
    fn new(failing_write: usize) -> Self {
        Self {
            failing_write,
            writes: 0,
        }
    }
}

impl io::Write for LimitedWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.writes += 1;
        if self.writes - 1 == self.failing_write {
            return Err(io::Error::other("closed"));
        }
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Counts the writes of a run that completes, and then makes sure that each single write failure
/// ends the run with an error.
/// `$call` is a future expression that writes to `$out`.
macro_rules! assert_each_write_failure_is_reported {
    ($out:ident, $call:expr) => {{
        let mut counter = LimitedWriter::new(usize::MAX);
        {
            let $out = &mut counter;
            $call.await.unwrap();
        }
        let total = counter.writes;
        assert!(total > 1, "the run wrote only {total} times");
        for failing_write in 0..total {
            let mut writer = LimitedWriter::new(failing_write);
            let error = {
                let $out = &mut writer;
                $call.await.unwrap_err()
            };
            assert_eq!(error.to_string(), "closed", "at write {failing_write}");
        }
    }};
}

#[tokio::test]
async fn print_provider_layers_stops_when_the_event_fetch_fails() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, provider) = day_and_provider(clock, date);
    let backend = FailingEventsBackend(MockBackend::seeded_at_in(&berlin(), date));
    let mut out = Vec::new();

    let completed = print_provider_layers(&mut out, &backend, &day, provider)
        .await
        .unwrap();

    assert!(!completed);
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "
EventKit authorization          FullAccess
EventKit response              unavailable (calendar service is unavailable: fetch failed)
"
    );
}

#[tokio::test]
async fn print_provider_layers_reports_each_failed_write() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, _) = day_and_provider(clock.clone(), date);
    let provider = three_day_provider(&clock, date);
    let backend = MockBackend::seeded_at_in(&berlin(), date);

    assert_each_write_failure_is_reported!(
        out,
        print_provider_layers(out, &backend, &day, provider)
    );
}

#[tokio::test]
async fn print_provider_layers_reports_each_failed_write_of_an_unavailable_provider() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, provider) = day_and_provider(clock, date);
    let backend = OfflineBackend::new("no helper");

    assert_each_write_failure_is_reported!(
        out,
        print_provider_layers(out, &backend, &day, provider)
    );
}

#[tokio::test]
async fn print_provider_layers_reports_each_failed_write_after_a_failed_fetch() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, provider) = day_and_provider(clock, date);
    let backend = FailingEventsBackend(MockBackend::seeded_at_in(&berlin(), date));

    assert_each_write_failure_is_reported!(
        out,
        print_provider_layers(out, &backend, &day, provider)
    );
}

#[tokio::test]
async fn print_provider_identities_reports_each_failed_write_of_a_duplicate_list() {
    let (_dir, _cache, events, _calendars, clock, date) = diagnostic_cache().await;
    let (_, provider) = day_and_provider(clock, date);
    let template = events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap();
    let mut moved = template.clone();
    moved.start = template.start + SignedDuration::from_hours(1);
    moved.end = moved.start + SignedDuration::from_hours(1);
    let pair = [template.clone(), moved];

    assert_each_write_failure_is_reported!(
        out,
        std::future::ready(print_provider_identities(out, &pair, provider))
    );
}

#[tokio::test]
async fn refresh_provider_range_reports_each_failed_write() {
    let (_dir, cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, _) = day_and_provider(clock.clone(), date);
    let provider = three_day_provider(&clock, date);
    let backend: Arc<dyn CalendarBackend> = Arc::new(MockBackend::seeded_at_in(&berlin(), date));

    assert_each_write_failure_is_reported!(
        out,
        refresh_provider_range(out, Arc::clone(&backend), &cache, &day, provider)
    );
}

#[tokio::test]
async fn print_local_layers_reports_each_failed_write() {
    let (_dir, cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, _) = day_and_provider(clock.clone(), date);
    let config = Config::default();
    assert_each_write_failure_is_reported!(
        out,
        std::future::ready(print_local_layers(out, &config, &cache, &day))
    );
}

#[tokio::test]
async fn print_local_layers_reports_each_failed_write_of_a_missing_range() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.sqlite3")).unwrap();
    let (day, _) = day_and_provider(clock.clone(), date);
    let config = Config::default();
    assert_each_write_failure_is_reported!(
        out,
        std::future::ready(print_local_layers(out, &config, &cache, &day))
    );
}

#[tokio::test]
async fn print_timeline_rectangles_reports_each_failed_write() {
    let rectangles = [
        TimelineRectangle {
            title: "Meeting".into(),
            lane: 0,
            lanes: 1,
            rect: Some(ScreenRect::new(10, 20, 30, 40)),
            in_bounds: true,
        },
        TimelineRectangle {
            title: "Clipped".into(),
            lane: 1,
            lanes: 2,
            rect: None,
            in_bounds: false,
        },
    ];
    assert_each_write_failure_is_reported!(
        out,
        std::future::ready(print_timeline_rectangles(out, &rectangles))
    );
}

/// A helper that connects and answers nothing that decodes ends the run after the provider
/// layers. The refresh does not run, so the cache stays without a fetched range.
#[cfg(unix)]
#[tokio::test]
async fn run_debug_events_skips_the_refresh_when_the_provider_layers_fail() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.sqlite3")).unwrap();
    let config = Config {
        service_path: Some(crate::cli::output::tests::answering_helper_script(
            dir.path(),
        )),
        ..Config::default()
    };
    let today = Clock::System.today();
    let tomorrow = today.tomorrow().unwrap();
    run_debug_events(&config, &cache, today, today, tomorrow, false, true)
        .await
        .unwrap();
    assert_eq!(cache.stats().unwrap().fetched_range_count, 0);
}

#[tokio::test]
async fn run_debug_events_with_the_mock_refreshes_the_day_only_on_request() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.sqlite3")).unwrap();
    let today = Clock::System.today();
    let tomorrow = today.tomorrow().unwrap();
    let config = Config::default();
    run_debug_events(&config, &cache, today, today, tomorrow, true, false)
        .await
        .unwrap();
    assert_eq!(cache.stats().unwrap().fetched_range_count, 0);
    run_debug_events(&config, &cache, today, today, tomorrow, true, true)
        .await
        .unwrap();
    let (start, end) = day_range_in(&Clock::System.zone(), today).unwrap();
    assert!(cache.range_is_fetched(start, end).unwrap());
    assert_eq!(cache.stats().unwrap().fetched_range_count, 1);
}
