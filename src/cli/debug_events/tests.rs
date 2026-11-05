use super::local_layers::{
    TimelineRectangle, print_local_layers, print_timeline_rectangles, renderer_rectangles,
};
use super::provider_layers::{
    duplicate_occurrence_ids, print_provider_identities, print_provider_layers,
    refresh_provider_range,
};
use super::{DiagnosticDay, ProviderRange, day_range_in, event_kind, print_event_diagnostic};
use agendr::{
    app::{App, Clock, Zoom},
    backend::{BackendError, BackendState, CalendarBackend, MockBackend, OfflineBackend},
    config::Config,
    hit_test::ScreenRect,
    model::{
        AlarmMutation, AuthorizationStatus, CalendarCapabilities, CalendarInfo, CalendarSource,
        CreateCalendarRequest, CreateCalendarResponse, DeleteCalendarRequest,
        DeleteCalendarResponse, Event as CalendarEvent, EventDraft, EventMutationTarget, EventSpan,
        EventTimeMutation, InvitationResponse, RenameCalendarRequest, RenameCalendarResponse,
        SetCalendarColorRequest, SetCalendarColorResponse, Snapshot,
    },
};
use async_trait::async_trait;
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::{America::Santiago, Europe::Berlin};
use std::{io, sync::Arc};
use tokio::sync::broadcast;

#[test]
fn day_range_reports_an_error_when_local_midnight_is_in_a_dst_gap() {
    // Chile moves the clocks from 00:00 to 01:00 on the first Sunday after 2 September.
    let change_day = NaiveDate::from_ymd_opt(2026, 9, 6).unwrap();
    assert!(
        Santiago
            .from_local_datetime(&change_day.and_time(NaiveTime::MIN))
            .earliest()
            .is_none(),
        "the test day must have no local midnight"
    );

    let error = day_range_in(&Santiago, change_day).unwrap_err();

    assert_eq!(
        error.to_string(),
        "local midnight of 2026-09-06 does not exist"
    );
}

#[test]
fn day_range_reports_an_error_when_the_next_midnight_is_in_a_dst_gap() {
    let day_before = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();

    let error = day_range_in(&Santiago, day_before).unwrap_err();

    assert_eq!(
        error.to_string(),
        "local midnight of 2026-09-06 does not exist"
    );
}

async fn diagnostic_cache() -> (
    tempfile::TempDir,
    agendr::cache::Cache,
    Vec<CalendarEvent>,
    Vec<CalendarInfo>,
    Clock,
    NaiveDate,
) {
    let zone = &Berlin;
    let date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    let instant = zone
        .from_local_datetime(&date.and_hms_opt(10, 0, 0).unwrap())
        .single()
        .unwrap();
    let clock = Clock::Fixed(instant);
    let backend = MockBackend::seeded_at_in(zone, date);
    let calendars = backend.calendars().await.unwrap();
    let start = Utc.with_ymd_and_hms(2026, 9, 1, 0, 0, 0).unwrap();
    let end = Utc.with_ymd_and_hms(2026, 9, 30, 0, 0, 0).unwrap();
    let events = backend.events(start, end, &[]).await.unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cache = agendr::cache::Cache::open(dir.path().join("cache.sqlite3")).unwrap();
    cache.save_calendars(&calendars).unwrap();
    cache.replace_events(start, end, &events).unwrap();
    cache
        .save_authorization(AuthorizationStatus::FullAccess)
        .unwrap();
    (dir, cache, events, calendars, clock, date)
}

#[tokio::test]
async fn diagnostic_day_contains_timed_and_all_day_events() {
    let (_dir, _cache, events, _calendars, clock, date) = diagnostic_cache().await;
    let zone = clock.zone();
    let (start, end) = day_range_in(&zone, date).unwrap();
    let next_date = date.succ_opt().unwrap();
    let day = DiagnosticDay {
        clock,
        date,
        next_date,
        start,
        end,
    };

    let timed = events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap();
    assert!(day.contains(timed));
    assert_eq!(event_kind(timed), "timed");

    let all_day = events
        .iter()
        .find(|event| event.id == "mock-all-day-one")
        .unwrap();
    assert!(day.contains(all_day));
    assert_eq!(event_kind(all_day), "trusted-all-day");

    let legacy = events
        .iter()
        .find(|event| event.id == "mock-all-day-legacy")
        .unwrap();
    assert_eq!(event_kind(legacy), "legacy-all-day");

    let mut outside = timed.clone();
    outside.start = end + Duration::hours(1);
    outside.end = outside.start + Duration::hours(1);
    assert!(!day.contains(&outside));
}

#[tokio::test]
async fn duplicate_occurrence_ids_groups_same_id_with_different_times() {
    let (_dir, _cache, events, _calendars, _clock, _date) = diagnostic_cache().await;
    let template = events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap();
    let first = template.clone();
    let mut second = template.clone();
    second.start = first.start + Duration::hours(1);
    second.end = second.start + Duration::hours(1);

    let occurrences = [first, second];
    let duplicates = duplicate_occurrence_ids(&occurrences);
    assert_eq!(duplicates.len(), 1);
    assert_eq!(duplicates.values().next().unwrap().len(), 2);
}

#[tokio::test]
async fn duplicate_occurrence_ids_ignores_repeated_identical_occurrences() {
    let (_dir, _cache, events, _calendars, _clock, _date) = diagnostic_cache().await;
    let review = events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap();
    let occurrences = [review.clone(), review.clone()];
    assert!(duplicate_occurrence_ids(&occurrences).is_empty());
}

/// Gives the diagnosed day and a provider range of that one day.
fn day_and_provider(clock: Clock, date: NaiveDate) -> (DiagnosticDay, ProviderRange) {
    let (start, end) = day_range_in(&clock.zone(), date).unwrap();
    let next_date = date.succ_opt().unwrap();
    let day = DiagnosticDay {
        clock,
        date,
        next_date,
        start,
        end,
    };
    let provider = ProviderRange {
        start_date: date,
        end_date: next_date,
        start,
        end,
    };
    (day, provider)
}

/// Gives a provider range of three days from `date`, wider than the diagnosed day.
fn three_day_provider(clock: Clock, date: NaiveDate) -> ProviderRange {
    let end_date = date + Duration::days(3);
    let zone = clock.zone();
    ProviderRange {
        start_date: date,
        end_date,
        start: day_range_in(&zone, date).unwrap().0,
        end: day_range_in(&zone, end_date).unwrap().0,
    }
}

/// Gives the event IDs of the event lines below `header`, in the order of the report.
fn event_ids_below<'text>(text: &'text str, header: &str) -> Vec<&'text str> {
    text.lines()
        .skip_while(|line| *line != header)
        .skip(1)
        .map_while(|line| line.strip_prefix("  id="))
        .filter_map(|line| line.split(" | ").next())
        .collect()
}

/// The mock events that touch 2026-09-10 in Berlin, sorted by ID.
const EVENTS_ON_THE_DAY: [&str; 6] = [
    "mock-all-day-multi",
    "mock-all-day-one",
    "mock-all-day-shifted",
    "mock-gym",
    "mock-review",
    "mock-standup",
];

fn sorted(mut ids: Vec<&str>) -> Vec<&str> {
    ids.sort_unstable();
    ids
}

#[tokio::test]
async fn print_event_diagnostic_writes_one_full_line_per_event() {
    let (_dir, _cache, events, calendars, clock, _date) = diagnostic_cache().await;
    let find = |id: &str| events.iter().find(|event| event.id == id).unwrap().clone();
    let review = find("mock-review");
    let mut recurring = review.clone();
    recurring.id = "recurring".into();
    recurring.has_recurrence = true;
    let mut detached = review.clone();
    detached.id = "detached".into();
    detached.is_detached = true;
    detached.provider_id = None;
    detached.series_id = Some("series".into());
    let mut both = recurring.clone();
    both.id = "both".into();
    both.is_detached = true;
    both.calendar_id = "removed".into();
    both.title = "Two\nlines".into();
    let all_day = find("mock-all-day-one");

    let mut out = Vec::new();
    print_event_diagnostic(
        &mut out,
        &[review, recurring, detached, both, all_day],
        &calendars,
        clock.zone(),
    )
    .unwrap();

    let times = "start=2026-09-10T11:00:00+00:00 (2026-09-10 13:00 +02:00) \
                 | end=2026-09-10T12:00:00+00:00 (2026-09-10 14:00 +02:00)";
    let review = "title=Architecture review | calendar=work (Work) | kind=timed";
    let expected = [
        format!(
            "  id=mock-review | provider_id=mock-review | series_id=unavailable | {review} | {times}"
        ),
        format!(
            "  id=recurring | provider_id=mock-review | series_id=unavailable | {review} | {times} recurring"
        ),
        format!(
            "  id=detached | provider_id=unavailable | series_id=series | {review} | {times} detached occurrence"
        ),
        format!(
            "  id=both | provider_id=mock-review | series_id=unavailable | title=Two lines \
             | calendar=removed (unknown calendar) | kind=timed | {times} recurring detached"
        ),
        "  id=mock-all-day-one | provider_id=mock-all-day-one | series_id=unavailable \
         | title=All-day fixture | calendar=personal (Personal) \
         | kind=trusted-all-day [2026-09-10, 2026-09-11) \
         | start=2026-09-10T00:00:00+00:00 (2026-09-10 02:00 +02:00) \
         | end=2026-09-11T00:00:00+00:00 (2026-09-11 02:00 +02:00)"
            .to_owned(),
    ];
    let text = String::from_utf8(out).unwrap();
    assert_eq!(text.lines().collect::<Vec<_>>(), expected);
}

#[tokio::test]
async fn print_local_layers_reports_the_count_of_every_layer() {
    let (_dir, cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, _) = day_and_provider(clock, date);
    let mut out = Vec::new();
    print_local_layers(&mut out, &Config::default(), &cache, day).unwrap();
    let text = String::from_utf8(out).unwrap();

    // The renderer draws a timed event as one segment per 15-minute row: 2 + 4 + 6 segments
    // for the 30, 60 and 90 minutes of the three timed events. The report merges the segments
    // of each event into one rectangle, so that the count matches the overlap placements and
    // each height covers the full event.
    let expected = "Event pipeline diagnostic: 2026-09-10 (local day)
Local transport range: [2026-09-09T22:00:00+00:00 , 2026-09-10T22:00:00+00:00)

Layer                         Count
-------------------------------------
Cache rows (direct SQLite)     6
Snapshot events                6
Calendar-enabled events        6 (before filter: 6)
visible_events Day             6
Agenda candidates for day      6
Timed timeline items           3
Timed overlap placements       3
All-day items                  3
Rendered timed rectangles      3
Day cache coverage             complete
Missing cache ranges           0

Renderer-aligned timed rectangles:
  title=Team stand-up | lane=0/1 | x=8 y=9 width=151 height=2 | in-bounds=true
  title=Architecture review | lane=0/1 | x=8 y=25 width=151 height=4 | in-bounds=true
  title=Gym | lane=0/1 | x=8 y=45 width=151 height=6 | in-bounds=true

Cached events touching 2026-09-10:
";
    assert!(text.starts_with(expected), "{text}");
    assert_eq!(
        sorted(event_ids_below(&text, "Cached events touching 2026-09-10:")),
        EVENTS_ON_THE_DAY
    );
}

#[tokio::test]
async fn print_local_layers_lists_the_missing_range_of_an_empty_cache() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let dir = tempfile::tempdir().unwrap();
    let cache = agendr::cache::Cache::open(dir.path().join("cache.sqlite3")).unwrap();
    let (day, _) = day_and_provider(clock, date);
    let mut out = Vec::new();
    print_local_layers(&mut out, &Config::default(), &cache, day).unwrap();
    let text = String::from_utf8(out).unwrap();

    let expected = "Cache rows (direct SQLite)     0
Snapshot events                0
Calendar-enabled events        0 (before filter: 0)
visible_events Day             0
Agenda candidates for day      0
Timed timeline items           0
Timed overlap placements       0
All-day items                  0
Rendered timed rectangles      0
Day cache coverage             incomplete
Missing cache ranges           1
  missing [2026-09-09T22:00:00+00:00 , 2026-09-10T22:00:00+00:00)

Renderer-aligned timed rectangles:
  unavailable (timeline geometry was not produced)

Cached events touching 2026-09-10:
";
    assert!(text.ends_with(expected), "{text}");
}

#[tokio::test]
async fn print_provider_layers_reports_mock_backend_events() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, _) = day_and_provider(clock, date);
    let provider = three_day_provider(clock, date);
    let backend = MockBackend::seeded_at_in(&Berlin, date);
    let mut out = Vec::new();
    assert!(
        print_provider_layers(&mut out, &backend, day, provider)
            .await
            .unwrap()
    );
    let text = String::from_utf8(out).unwrap();

    let expected = "
EventKit authorization          FullAccess

EventKit response              8 events in [2026-09-10 , 2026-09-13)
EventKit unique IDs            8
EventKit duplicate occurrence IDs none

EventKit events touching 2026-09-10:
";
    assert!(text.starts_with(expected), "{text}");
    assert_eq!(
        sorted(event_ids_below(
            &text,
            "EventKit events touching 2026-09-10:"
        )),
        EVENTS_ON_THE_DAY
    );
}

#[tokio::test]
async fn print_provider_layers_stops_when_the_provider_is_unavailable() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, provider) = day_and_provider(clock, date);
    let backend = OfflineBackend::new("no helper");
    let mut out = Vec::new();
    assert!(
        !print_provider_layers(&mut out, &backend, day, provider)
            .await
            .unwrap()
    );
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "
EventKit authorization          unavailable (calendar service is unavailable: no helper)
EventKit response              unavailable (calendar service is unavailable: no helper)
"
    );
}

#[tokio::test]
async fn print_provider_identities_lists_duplicate_occurrences() {
    let (_dir, _cache, events, _calendars, clock, date) = diagnostic_cache().await;
    let (_, provider) = day_and_provider(clock, date);
    let template = events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap();
    let mut moved = template.clone();
    moved.start = template.start + Duration::hours(1);
    moved.end = moved.start + Duration::hours(1);
    moved.title = "Moved\nreview".into();
    let gym = events.iter().find(|event| event.id == "mock-gym").unwrap();

    let mut out = Vec::new();
    print_provider_identities(&mut out, &[template.clone(), gym.clone(), moved], provider).unwrap();

    assert_eq!(
        String::from_utf8(out).unwrap(),
        "
EventKit response              3 events in [2026-09-10 , 2026-09-11)
EventKit unique IDs            2
EventKit duplicate occurrence identities:
  id=mock-review:
    start=2026-09-10T11:00:00+00:00 end=2026-09-10T12:00:00+00:00 provider_id=mock-review series_id=unavailable calendar=work title=Architecture review
    start=2026-09-10T12:00:00+00:00 end=2026-09-10T13:00:00+00:00 provider_id=mock-review series_id=unavailable calendar=work title=Moved review
"
    );
}

#[tokio::test]
async fn print_provider_identities_reports_no_duplicates() {
    let (_dir, _cache, events, _calendars, clock, date) = diagnostic_cache().await;
    let (_, provider) = day_and_provider(clock, date);
    let mut out = Vec::new();
    print_provider_identities(&mut out, &events[..2], provider).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "
EventKit response              2 events in [2026-09-10 , 2026-09-11)
EventKit unique IDs            2
EventKit duplicate occurrence IDs none
"
    );
}

#[tokio::test]
async fn print_timeline_rectangles_handles_empty_and_nonempty() {
    let mut out = Vec::new();
    print_timeline_rectangles(&mut out, &[]).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "\nRenderer-aligned timed rectangles:\n  unavailable (timeline geometry was not produced)\n"
    );

    let rectangle = TimelineRectangle {
        title: "Meeting".into(),
        lane: 0,
        lanes: 1,
        rect: Some(ScreenRect::new(10, 20, 30, 40)),
        in_bounds: true,
    };
    let clipped = TimelineRectangle {
        title: "Clipped".into(),
        lane: 1,
        lanes: 2,
        rect: None,
        in_bounds: false,
    };
    let mut out = Vec::new();
    print_timeline_rectangles(&mut out, &[rectangle, clipped]).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "
Renderer-aligned timed rectangles:
  title=Meeting | lane=0/1 | x=10 y=20 width=30 height=40 | in-bounds=true
  title=Clipped | lane=1/2 | rectangle=clipped | in-bounds=false
"
    );
}

#[tokio::test]
async fn renderer_rectangles_returns_empty_when_view_is_not_day() {
    let (_dir, _cache, events, _calendars, clock, date) = diagnostic_cache().await;
    let snapshot = Snapshot {
        calendars: vec![],
        events,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    };
    let mut app = App::with_clock(Config::default(), snapshot, clock);
    app.zoom = Zoom::Days(7);
    app.active_date = date;
    let visible = app.visible_events();
    let (timed, all_day, rectangles) = renderer_rectangles(&app, &visible, &[]);
    assert_eq!(timed, 0);
    assert_eq!(all_day, 0);
    assert!(rectangles.is_empty());
}

#[tokio::test]
async fn refresh_provider_range_fills_an_empty_cache() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let dir = tempfile::tempdir().unwrap();
    let cache = agendr::cache::Cache::open(dir.path().join("cache.sqlite3")).unwrap();
    let (day, _) = day_and_provider(clock, date);
    let provider = three_day_provider(clock, date);
    let rows = || {
        cache
            .events_intersecting_diagnostic_day(day.start, day.end, day.date, day.next_date)
            .unwrap()
    };
    assert!(rows().is_empty());

    let backend = Arc::new(MockBackend::seeded_at_in(&Berlin, date));
    let mut out = Vec::new();
    refresh_provider_range(&mut out, backend, &cache, day, provider)
        .await
        .unwrap();

    assert_eq!(
        String::from_utf8(out).unwrap(),
        "
Authoritative cache refresh     completed for [2026-09-10 , 2026-09-13)
Cache rows after refresh        6
Snapshot events after refresh   6
"
    );
    let cached = rows();
    assert_eq!(
        sorted(cached.iter().map(|event| event.id.as_str()).collect()),
        EVENTS_ON_THE_DAY
    );
}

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
        _start: DateTime<Utc>,
        _end: DateTime<Utc>,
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
    let backend = FailingEventsBackend(MockBackend::seeded_at_in(&Berlin, date));
    let mut out = Vec::new();

    let completed = print_provider_layers(&mut out, &backend, day, provider)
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
    let (day, _) = day_and_provider(clock, date);
    let provider = three_day_provider(clock, date);
    let backend = MockBackend::seeded_at_in(&Berlin, date);

    assert_each_write_failure_is_reported!(
        out,
        print_provider_layers(out, &backend, day, provider)
    );
}

#[tokio::test]
async fn print_provider_layers_reports_each_failed_write_of_an_unavailable_provider() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, provider) = day_and_provider(clock, date);
    let backend = OfflineBackend::new("no helper");

    assert_each_write_failure_is_reported!(
        out,
        print_provider_layers(out, &backend, day, provider)
    );
}

#[tokio::test]
async fn print_provider_layers_reports_each_failed_write_after_a_failed_fetch() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, provider) = day_and_provider(clock, date);
    let backend = FailingEventsBackend(MockBackend::seeded_at_in(&Berlin, date));

    assert_each_write_failure_is_reported!(
        out,
        print_provider_layers(out, &backend, day, provider)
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
    moved.start = template.start + Duration::hours(1);
    moved.end = moved.start + Duration::hours(1);
    let pair = [template.clone(), moved];

    assert_each_write_failure_is_reported!(
        out,
        std::future::ready(print_provider_identities(out, &pair, provider))
    );
}

#[tokio::test]
async fn refresh_provider_range_reports_each_failed_write() {
    let (_dir, cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, _) = day_and_provider(clock, date);
    let provider = three_day_provider(clock, date);
    let backend: Arc<dyn CalendarBackend> = Arc::new(MockBackend::seeded_at_in(&Berlin, date));

    assert_each_write_failure_is_reported!(
        out,
        refresh_provider_range(out, Arc::clone(&backend), &cache, day, provider)
    );
}
