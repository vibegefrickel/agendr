//! Shared EventKit-to-cache range loading.
//!
//! All intervals use half-open `[start, end)` UTC semantics. The loader fetches
//! all accessible calendars, then leaves calendar visibility as a local UI
//! filter; that makes `fetched_ranges` independent of sidebar state.

use crate::{
    backend::CalendarBackend,
    cache::{Cache, DateRange},
    model::{CalendarDateRange, Event, FetchRequest, InstantRange, Snapshot},
};
use chrono::{DateTime, Utc};
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use tracing::Level;

static PIPELINE_TRACE_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// The log target of the fetch-to-cache pipeline counts and events.
const PIPELINE: &str = "carl::range::pipeline";
/// The log target of the occurrence identity audit.
const IDENTITY: &str = "carl::range::identity";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeReason {
    VisibleDay,
    VisibleWeek,
    VisibleMonth,
    AgendaPage,
    SearchTarget,
    Preload,
    EventKitChange,
    BackgroundRefresh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RangePriority {
    Critical,
    Interactive,
    Preload,
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeRequest {
    pub id: u64,
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    /// Calendar-date inclusion required by a visible all-day view. Cache
    /// coverage remains keyed only by the UTC transport interval.
    pub all_day_range: Option<CalendarDateRange>,
    pub reason: RangeReason,
    pub priority: RangePriority,
}

pub struct RangeLoader {
    backend: Arc<dyn CalendarBackend>,
    cache: Cache,
}

impl RangeLoader {
    pub fn new(backend: Arc<dyn CalendarBackend>, cache: Cache) -> Self {
        Self { backend, cache }
    }

    /// Fetches only uncovered gaps. A successful empty response is committed as
    /// coverage by `Cache::replace_events`, preventing repeat loads.
    pub async fn ensure_range(&self, request: RangeRequest) -> Result<Snapshot, String> {
        let gaps = self
            .cache
            .missing_ranges(request.start, request.end)
            .map_err(|error| error.to_string())?;
        self.load_gaps(gaps, request.all_day_range).await
    }

    /// Reconciles an authoritative range even if it was fetched previously.
    /// Used by explicit/notification refreshes, while ordinary navigation uses
    /// `ensure_range` to avoid duplicate `EventKit` queries.
    pub async fn refresh_range(&self, request: RangeRequest) -> Result<Snapshot, String> {
        self.load_gaps(
            vec![DateRange {
                start: request.start,
                end: request.end,
            }],
            request.all_day_range,
        )
        .await
    }

    async fn load_gaps(
        &self,
        gaps: Vec<DateRange>,
        all_day_range: Option<CalendarDateRange>,
    ) -> Result<Snapshot, String> {
        if gaps.is_empty() {
            return self
                .cache
                .load_snapshot()
                .map_err(|error| error.to_string());
        }
        let calendars = self
            .backend
            .calendars()
            .await
            .map_err(|error| error.to_string())?;
        self.cache
            .save_calendars(&calendars)
            .map_err(|error| error.to_string())?;
        let ids = calendars
            .iter()
            .map(|calendar| calendar.id.clone())
            .collect::<Vec<_>>();
        for gap in gaps.into_iter().flat_map(fetch_chunks) {
            let trace = PIPELINE_TRACE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
            // The counts need extra cache reads, so carl reads only for an enabled log.
            let pipeline_debug = tracing::enabled!(target: PIPELINE, Level::DEBUG);
            let identity_debug = tracing::enabled!(target: IDENTITY, Level::DEBUG);
            let cache_before = if pipeline_debug {
                self.cache
                    .load_snapshot()
                    .ok()
                    .map(|snapshot| snapshot.events.len())
            } else {
                None
            };
            let events = self
                .backend
                .fetch_events(
                    FetchRequest {
                        instant_range: InstantRange {
                            start: gap.start,
                            end: gap.end,
                        },
                        all_day_range,
                    },
                    &ids,
                )
                .await
                .map_err(|error| error.to_string())?;
            let diagnostics = GapDiagnostics {
                trace,
                start: gap.start,
                end: gap.end,
                events: &events,
                cache_before,
            };
            pipeline_log(&diagnostics, "backend", None);
            cache_identity_log(&diagnostics, "before", None);
            self.cache
                .replace_events(gap.start, gap.end, &events)
                .map_err(|error| error.to_string())?;
            let persisted = if identity_debug || pipeline_debug {
                let snapshot = self
                    .cache
                    .load_snapshot()
                    .map_err(|error| error.to_string())?;
                Some(snapshot.events)
            } else {
                None
            };
            if let Some(persisted) = &persisted {
                cache_identity_log(&diagnostics, "after", Some(persisted));
            }
            // A date directive enables only the event lines, so they run without the counts.
            pipeline_log(&diagnostics, "cache", persisted.as_deref());
        }
        self.cache
            .load_snapshot()
            .map_err(|error| error.to_string())
    }
}

/// The longest span of one `fetchEvents` request. `EventKit` matches only the first four years
/// of a longer span. Without the limit, the cache deletes the rest and marks it as fetched.
/// Three years stay below the limit and keep the default window in one request.
const MAX_FETCH_DAYS: i64 = 3 * 365;

/// Splits a gap into requests below the `EventKit` limit, so that each chunk records its own
/// coverage only after the backend returned it.
fn fetch_chunks(gap: DateRange) -> impl Iterator<Item = DateRange> {
    let span = chrono::Duration::days(MAX_FETCH_DAYS);
    std::iter::successors(Some(gap.start), move |&start| {
        Some(start + span).filter(|&next| next < gap.end)
    })
    .map(move |start| DateRange {
        start,
        end: (start + span).min(gap.end),
    })
}

/// One fetched gap, so that the pipeline and identity logs share their facts.
struct GapDiagnostics<'a> {
    trace: u64,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
    events: &'a [Event],
    cache_before: Option<usize>,
}

/// Logs the counts of one gap at `debug`. The lines with event titles are `trace` events in a
/// `pipeline` span with the UTC start date, so that a filter can select one day.
fn pipeline_log(gap: &GapDiagnostics<'_>, phase: &str, persisted: Option<&[Event]>) {
    if tracing::enabled!(target: PIPELINE, Level::DEBUG) {
        let unique = gap
            .events
            .iter()
            .map(|event| &event.id)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        tracing::debug!(
            target: PIPELINE,
            trace = gap.trace,
            phase,
            requested_start = %gap.start.to_rfc3339(),
            requested_end = %gap.end.to_rfc3339(),
            backend_events = gap.events.len(),
            backend_unique_ids = unique,
            recurring_events = gap.events.iter().filter(|event| event.has_recurrence).count(),
            cache_before = ?gap.cache_before,
            cache_after = ?persisted.map(<[Event]>::len),
            cache_write_mode = "replace",
            fetched_range_recorded = phase == "cache",
            "pipeline gap"
        );
    }
    for event in gap.events {
        tracing::trace_span!(target: PIPELINE, "pipeline", date = %event.start.date_naive())
            .in_scope(|| {
                tracing::trace!(
                    target: PIPELINE,
                    trace = gap.trace,
                    phase,
                    title = ?event.title,
                    id = %event.id,
                    provider_id = event.provider_id.as_deref().unwrap_or("unavailable"),
                    series_id = event.series_id.as_deref().unwrap_or("unavailable"),
                    start = %event.start.to_rfc3339(),
                    calendar_id = %event.calendar_id,
                    "pipeline event"
                );
            });
    }
}

/// Persistence diagnostic for audits of recurring-occurrence identity. It reports only the
/// provider IDs and the transport instants at `debug`, and the titles only at `trace`. It does
/// not change the fetch coverage or the cache.
fn cache_identity_log(gap: &GapDiagnostics<'_>, phase: &str, persisted: Option<&[Event]>) {
    if !tracing::enabled!(target: IDENTITY, Level::DEBUG) {
        return;
    }
    let mut by_id = std::collections::BTreeMap::<&str, Vec<&Event>>::new();
    for event in gap.events {
        by_id.entry(&event.id).or_default().push(event);
    }
    tracing::debug!(
        target: IDENTITY,
        phase,
        range_start = %gap.start.to_rfc3339(),
        range_end = %gap.end.to_rfc3339(),
        incoming_events = gap.events.len(),
        unique_ids = by_id.len(),
        "identity gap"
    );
    for (id, occurrences) in by_id.iter().filter(|(_, events)| events.len() > 1) {
        tracing::debug!(target: IDENTITY, id, occurrences = occurrences.len(), "identity duplicate");
        for event in occurrences {
            tracing::trace!(
                target: IDENTITY,
                id,
                start = %event.start.to_rfc3339(),
                end = %event.end.to_rfc3339(),
                provider_id = event.provider_id.as_deref().unwrap_or("unavailable"),
                series_id = event.series_id.as_deref().unwrap_or("unavailable"),
                calendar = %event.calendar_id,
                title = %event.title.replace(['\n', '\r'], " "),
                "identity duplicate occurrence"
            );
        }
    }
    let Some(persisted) = persisted else {
        return;
    };
    let surviving = gap
        .events
        .iter()
        .filter(|candidate| {
            persisted.iter().any(|event| {
                event.id == candidate.id
                    && event.start == candidate.start
                    && event.end == candidate.end
            })
        })
        .count();
    tracing::debug!(
        target: IDENTITY,
        phase,
        incoming_occurrences_surviving = surviving,
        incoming_occurrences_missing = gap.events.len().saturating_sub(surviving),
        "identity survival"
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::MockBackend;

    #[tokio::test]
    async fn ensure_range_records_coverage_for_the_requested_interval() {
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let backend = Arc::new(MockBackend::seeded());
        let loader = RangeLoader::new(backend, cache.clone());
        let request = RangeRequest {
            id: 1,
            start: "2030-01-01T00:00:00Z".parse().unwrap(),
            end: "2030-02-01T00:00:00Z".parse().unwrap(),
            all_day_range: None,
            reason: RangeReason::VisibleMonth,
            priority: RangePriority::Interactive,
        };
        loader.ensure_range(request).await.unwrap();
        assert!(cache.range_is_fetched(request.start, request.end).unwrap());
        assert_eq!(cache.stats().unwrap().fetched_range_count, 1);
    }

    #[tokio::test]
    async fn trusted_all_day_fixture_survives_fetch_and_cache_despite_shifted_instants() {
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let backend = Arc::new(MockBackend::seeded());
        let loader = RangeLoader::new(backend, cache.clone());
        let request = RangeRequest {
            id: 2,
            start: "2026-09-10T00:00:00Z".parse().unwrap(),
            end: "2026-09-11T00:00:00Z".parse().unwrap(),
            all_day_range: Some(CalendarDateRange {
                start_date: chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
                end_date_exclusive: chrono::NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
            }),
            reason: RangeReason::VisibleDay,
            priority: RangePriority::Critical,
        };
        let snapshot = loader.ensure_range(request).await.unwrap();
        let event = snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-all-day-shifted")
            .unwrap();
        assert_eq!(
            event.all_day_date_range(),
            Some((
                chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
                chrono::NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
            ))
        );
        assert!(cache.range_is_fetched(request.start, request.end).unwrap());
    }

    #[tokio::test]
    async fn authoritative_refresh_replaces_a_complete_but_stale_day_with_all_provider_events() {
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let backend = Arc::new(MockBackend::seeded());
        let request = RangeRequest {
            id: 3,
            start: "2026-08-27T00:00:00Z".parse().unwrap(),
            end: "2026-08-28T00:00:00Z".parse().unwrap(),
            all_day_range: Some(CalendarDateRange {
                start_date: chrono::NaiveDate::from_ymd_opt(2026, 8, 27).unwrap(),
                end_date_exclusive: chrono::NaiveDate::from_ymd_opt(2026, 8, 28).unwrap(),
            }),
            reason: RangeReason::VisibleDay,
            priority: RangePriority::Interactive,
        };
        let template = backend
            .events(
                Utc::now() - chrono::Duration::days(7),
                Utc::now() + chrono::Duration::days(7),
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
                event.id = format!("refreshed-{index}");
                event.start = format!("2026-08-27T{:02}:00:00Z", 8 + index)
                    .parse()
                    .unwrap();
                event.end = format!("2026-08-27T{:02}:30:00Z", 8 + index)
                    .parse()
                    .unwrap();
                event
            })
            .collect::<Vec<_>>();
        cache
            .replace_events(request.start, request.end, &provider_events[..4])
            .unwrap();
        assert!(cache.range_is_fetched(request.start, request.end).unwrap());
        backend.set_events_for_test(provider_events);

        let snapshot = RangeLoader::new(backend, cache.clone())
            .refresh_range(request)
            .await
            .unwrap();
        assert_eq!(snapshot.events.len(), 8);
        assert_eq!(cache.load_snapshot().unwrap().events.len(), 8);
    }

    /// Collects the log text of a test subscriber.
    struct CapturedWriter(Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for CapturedWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    /// A subscriber with the `CARL_LOG` directives, and the buffer that gets its log text.
    fn capturing_subscriber(
        directives: &str,
    ) -> (
        impl tracing::Subscriber + Send + Sync,
        Arc<std::sync::Mutex<Vec<u8>>>,
    ) {
        use tracing_subscriber::layer::SubscriberExt as _;
        let buffer = Arc::new(std::sync::Mutex::new(Vec::new()));
        let writer = Arc::clone(&buffer);
        let subscriber = tracing_subscriber::registry()
            .with(tracing_subscriber::EnvFilter::new(directives))
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(move || CapturedWriter(Arc::clone(&writer))),
            );
        (subscriber, buffer)
    }

    /// Runs `log` under the `CARL_LOG` directives and returns what the log file gets.
    fn captured_log(directives: &str, log: impl FnOnce()) -> String {
        let (subscriber, buffer) = capturing_subscriber(directives);
        tracing::subscriber::with_default(subscriber, log);
        String::from_utf8(buffer.lock().unwrap().clone()).unwrap()
    }

    /// Two occurrences with the same ID on two days, so that each log line has a reason.
    async fn two_days_of_events() -> Vec<Event> {
        let template = MockBackend::seeded()
            .events(
                Utc::now() - chrono::Duration::days(7),
                Utc::now() + chrono::Duration::days(7),
                &[],
            )
            .await
            .unwrap()
            .into_iter()
            .find(|event| !event.all_day)
            .unwrap();
        [
            ("Selected day", "2026-10-17T09:00:00Z"),
            ("Other day", "2026-10-18T09:00:00Z"),
        ]
        .into_iter()
        .map(|(title, start)| {
            let mut event = template.clone();
            "duplicate".clone_into(&mut event.id);
            title.clone_into(&mut event.title);
            event.start = start.parse().unwrap();
            event.end = event.start + chrono::Duration::hours(1);
            event
        })
        .collect()
    }

    /// Writes both phases of the pipeline and identity logs for `events`.
    fn log_both_phases(events: &[Event]) {
        let diagnostics = GapDiagnostics {
            trace: 1,
            start: "2026-10-17T00:00:00Z".parse().unwrap(),
            end: "2026-10-19T00:00:00Z".parse().unwrap(),
            events,
            cache_before: Some(0),
        };
        pipeline_log(&diagnostics, "backend", None);
        cache_identity_log(&diagnostics, "before", None);
        cache_identity_log(&diagnostics, "after", Some(events));
        pipeline_log(&diagnostics, "cache", Some(events));
    }

    #[tokio::test]
    async fn a_date_directive_logs_only_the_pipeline_events_of_that_day() {
        let events = two_days_of_events().await;
        let log = captured_log("carl::range[pipeline{date=2026-10-17}]=trace", || {
            log_both_phases(&events);
        });
        assert!(log.contains("\"Selected day\""), "{log}");
        assert!(!log.contains("Other day"), "{log}");
        assert!(!log.contains("pipeline gap"), "{log}");
    }

    #[tokio::test]
    async fn the_counts_come_at_debug_and_the_titles_only_at_trace() {
        let events = two_days_of_events().await;
        for directives in ["warn", "info"] {
            let log = captured_log(directives, || log_both_phases(&events));
            assert_eq!(log, "", "{directives}");
        }
        let log = captured_log("debug", || log_both_phases(&events));
        for line in [
            "pipeline gap",
            "identity gap",
            "identity duplicate",
            "identity survival",
        ] {
            assert!(log.contains(line), "{line}: {log}");
        }
        assert!(
            !log.contains("Selected day") && !log.contains("Other day"),
            "{log}"
        );
        let log = captured_log("carl::range=trace", || log_both_phases(&events));
        assert!(log.contains("identity duplicate occurrence"), "{log}");
        assert!(
            log.contains("Selected day") && log.contains("Other day"),
            "{log}"
        );
    }

    #[tokio::test]
    async fn a_date_directive_alone_logs_the_events_of_both_load_phases() {
        let backend = Arc::new(MockBackend::seeded());
        let start = Utc::now() - chrono::Duration::days(7);
        let end = Utc::now() + chrono::Duration::days(7);
        let selected = backend
            .events(start, end, &[])
            .await
            .unwrap()
            .into_iter()
            .find(|event| !event.all_day)
            .unwrap();
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let loader = RangeLoader::new(backend, cache);
        let (subscriber, buffer) = capturing_subscriber(&format!(
            "carl::range[pipeline{{date={}}}]=trace",
            selected.start.date_naive()
        ));
        // The test runtime has one thread, so the default subscriber covers each `await`.
        let guard = tracing::subscriber::set_default(subscriber);
        loader
            .refresh_range(RangeRequest {
                id: 4,
                start,
                end,
                all_day_range: None,
                reason: RangeReason::BackgroundRefresh,
                priority: RangePriority::Background,
            })
            .await
            .unwrap();
        drop(guard);
        let log = String::from_utf8(buffer.lock().unwrap().clone()).unwrap();
        let title = format!("title={:?}", selected.title);
        for phase in ["phase=\"backend\"", "phase=\"cache\""] {
            assert!(
                log.lines()
                    .any(|line| line.contains(phase) && line.contains(&title)),
                "{phase} {title}: {log}"
            );
        }
    }

    /// A range request for `[start, end)` without calendar-date intent.
    fn request(start: DateTime<Utc>, end: DateTime<Utc>) -> RangeRequest {
        RangeRequest {
            id: 5,
            start,
            end,
            all_day_range: None,
            reason: RangeReason::VisibleWeek,
            priority: RangePriority::Interactive,
        }
    }

    /// A loader whose backend fails each call with `reason`.
    fn offline_loader(cache: &Cache, reason: &str) -> RangeLoader {
        RangeLoader::new(
            Arc::new(crate::backend::OfflineBackend::new(reason)),
            cache.clone(),
        )
    }

    #[tokio::test]
    async fn backend_failure_is_returned_and_records_no_coverage() {
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let start = "2030-03-01T00:00:00Z".parse().unwrap();
        let end = "2030-03-08T00:00:00Z".parse().unwrap();
        let error = offline_loader(&cache, "Helfer fehlt 🙈")
            .ensure_range(request(start, end))
            .await
            .unwrap_err();
        assert_eq!(error, "calendar service is unavailable: Helfer fehlt 🙈");
        assert!(!cache.range_is_fetched(start, end).unwrap());
        assert_eq!(cache.stats().unwrap().fetched_range_count, 0);
    }

    #[tokio::test]
    async fn covered_range_loads_from_the_cache_without_the_backend() {
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let start = "2030-03-01T00:00:00Z".parse().unwrap();
        let end = "2030-03-08T00:00:00Z".parse().unwrap();
        RangeLoader::new(Arc::new(MockBackend::seeded()), cache.clone())
            .ensure_range(request(start, end))
            .await
            .unwrap();
        let offline = offline_loader(&cache, "offline");
        let snapshot = offline.ensure_range(request(start, end)).await.unwrap();
        assert!(!snapshot.calendars.is_empty());
        let inner = request(
            "2030-03-02T00:00:00Z".parse().unwrap(),
            "2030-03-03T00:00:00Z".parse().unwrap(),
        );
        assert!(offline.ensure_range(inner).await.is_ok());
        assert!(offline.refresh_range(inner).await.is_err());
    }

    #[tokio::test]
    async fn empty_or_reversed_request_reads_the_cache_without_the_backend() {
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let instant: DateTime<Utc> = "2030-03-01T00:00:00Z".parse().unwrap();
        let offline = offline_loader(&cache, "offline");
        let snapshot = offline
            .ensure_range(request(instant, instant))
            .await
            .unwrap();
        assert!(snapshot.events.is_empty());
        assert!(
            offline
                .ensure_range(request(instant + chrono::Duration::days(1), instant))
                .await
                .is_ok()
        );
        assert_eq!(cache.stats().unwrap().fetched_range_count, 0);
    }

    #[tokio::test]
    async fn partial_coverage_fetches_only_the_gaps_and_merges_them() {
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let day = chrono::Duration::days(1);
        let start: DateTime<Utc> = "2030-03-01T00:00:00Z".parse().unwrap();
        cache
            .replace_events(start + day, start + day * 2, &[])
            .unwrap();
        cache
            .replace_events(start + day * 3, start + day * 4, &[])
            .unwrap();
        RangeLoader::new(Arc::new(MockBackend::seeded()), cache.clone())
            .ensure_range(request(start, start + day * 5))
            .await
            .unwrap();
        assert!(cache.range_is_fetched(start, start + day * 5).unwrap());
        assert_eq!(cache.stats().unwrap().fetched_range_count, 1);
    }

    #[tokio::test]
    async fn local_dst_day_is_covered_exactly_by_its_utc_bounds() {
        let berlin = chrono_tz::Europe::Berlin;
        let day = |date: chrono::NaiveDate| {
            use chrono::TimeZone as _;
            berlin
                .from_local_datetime(&date.and_hms_opt(0, 0, 0).unwrap())
                .earliest()
                .unwrap()
                .with_timezone(&Utc)
        };
        let date = chrono::NaiveDate::from_ymd_opt(2026, 10, 25).unwrap();
        let (start, end) = (day(date), day(date.succ_opt().unwrap()));
        assert_eq!(end - start, chrono::Duration::hours(25));
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        RangeLoader::new(Arc::new(MockBackend::seeded()), cache.clone())
            .ensure_range(RangeRequest {
                all_day_range: Some(CalendarDateRange {
                    start_date: date,
                    end_date_exclusive: date.succ_opt().unwrap(),
                }),
                ..request(start, end)
            })
            .await
            .unwrap();
        assert!(cache.range_is_fetched(start, end).unwrap());
        let second = chrono::Duration::seconds(1);
        assert_eq!(
            cache.missing_ranges(start - second, end + second).unwrap(),
            [
                DateRange {
                    start: start - second,
                    end: start,
                },
                DateRange {
                    start: end,
                    end: end + second,
                },
            ]
        );
    }

    /// Copies the `EventKit` predicate limit: a span longer than four years loses its tail.
    /// A request that starts at or after `fail_from` fails.
    struct FourYearBackend {
        inner: MockBackend,
        fail_from: DateTime<Utc>,
    }

    #[async_trait::async_trait]
    impl CalendarBackend for FourYearBackend {
        async fn authorization_status(
            &self,
        ) -> Result<crate::model::AuthorizationStatus, crate::backend::BackendError> {
            self.inner.authorization_status().await
        }
        async fn request_access(
            &self,
        ) -> Result<crate::model::AuthorizationStatus, crate::backend::BackendError> {
            self.inner.request_access().await
        }
        async fn calendars(
            &self,
        ) -> Result<Vec<crate::model::CalendarInfo>, crate::backend::BackendError> {
            self.inner.calendars().await
        }
        async fn calendar_capabilities(
            &self,
        ) -> Result<crate::model::CalendarCapabilities, crate::backend::BackendError> {
            self.inner.calendar_capabilities().await
        }
        async fn calendar_sources(
            &self,
        ) -> Result<Vec<crate::model::CalendarSource>, crate::backend::BackendError> {
            self.inner.calendar_sources().await
        }
        async fn create_calendar(
            &self,
            request: crate::model::CreateCalendarRequest,
        ) -> Result<crate::model::CreateCalendarResponse, crate::backend::BackendError> {
            self.inner.create_calendar(request).await
        }
        async fn rename_calendar(
            &self,
            request: crate::model::RenameCalendarRequest,
        ) -> Result<crate::model::RenameCalendarResponse, crate::backend::BackendError> {
            self.inner.rename_calendar(request).await
        }
        async fn set_calendar_color(
            &self,
            request: crate::model::SetCalendarColorRequest,
        ) -> Result<crate::model::SetCalendarColorResponse, crate::backend::BackendError> {
            self.inner.set_calendar_color(request).await
        }
        async fn delete_calendar(
            &self,
            request: crate::model::DeleteCalendarRequest,
        ) -> Result<crate::model::DeleteCalendarResponse, crate::backend::BackendError> {
            self.inner.delete_calendar(request).await
        }
        async fn events(
            &self,
            start: DateTime<Utc>,
            end: DateTime<Utc>,
            calendar_ids: &[String],
        ) -> Result<Vec<Event>, crate::backend::BackendError> {
            if start >= self.fail_from {
                return Err(crate::backend::BackendError::Unavailable(
                    "chunk failure".into(),
                ));
            }
            let end = end.min(start + chrono::Duration::days(4 * 365));
            self.inner.events(start, end, calendar_ids).await
        }
        async fn create_event(
            &self,
            event: crate::model::EventDraft,
        ) -> Result<Event, crate::backend::BackendError> {
            self.inner.create_event(event).await
        }
        async fn update_event(
            &self,
            event: crate::model::EventDraft,
            span: crate::model::EventSpan,
            alarms: crate::model::AlarmMutation,
            time_mutation: crate::model::EventTimeMutation,
        ) -> Result<Event, crate::backend::BackendError> {
            self.inner
                .update_event(event, span, alarms, time_mutation)
                .await
        }
        async fn delete_event(
            &self,
            target: crate::model::EventMutationTarget,
            span: crate::model::EventSpan,
        ) -> Result<(), crate::backend::BackendError> {
            self.inner.delete_event(target, span).await
        }
        async fn respond_to_invitation(
            &self,
            id: &str,
            response: crate::model::InvitationResponse,
        ) -> Result<(), crate::backend::BackendError> {
            self.inner.respond_to_invitation(id, response).await
        }
        fn subscribe_changes(&self) -> tokio::sync::broadcast::Receiver<()> {
            self.inner.subscribe_changes()
        }
        fn subscribe_backend_state(
            &self,
        ) -> tokio::sync::broadcast::Receiver<crate::backend::BackendState> {
            self.inner.subscribe_backend_state()
        }
    }

    #[tokio::test]
    async fn a_long_refresh_keeps_the_events_after_year_four_and_records_only_fetched_chunks() {
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let start: DateTime<Utc> = "2026-01-01T00:00:00Z".parse().unwrap();
        let year = chrono::Duration::days(365);
        let inner = MockBackend::seeded();
        let mut late = two_days_of_events().await.remove(0);
        late.id = "year-five".into();
        late.start = start + year * 5;
        late.end = late.start + chrono::Duration::hours(1);
        inner.set_events_for_test(vec![late]);
        let succeeding = FourYearBackend {
            inner,
            fail_from: start + year * 100,
        };
        let snapshot = RangeLoader::new(Arc::new(succeeding), cache.clone())
            .refresh_range(request(start, start + year * 6))
            .await
            .unwrap();
        assert!(snapshot.events.iter().any(|event| event.id == "year-five"));
        assert!(cache.range_is_fetched(start, start + year * 6).unwrap());

        let failing = FourYearBackend {
            inner: MockBackend::seeded(),
            fail_from: start + year * 9,
        };
        let error = RangeLoader::new(Arc::new(failing), cache.clone())
            .ensure_range(request(start, start + year * 12))
            .await
            .unwrap_err();
        assert!(error.contains("chunk failure"), "{error}");
        assert!(cache.range_is_fetched(start, start + year * 9).unwrap());
        assert!(
            !cache
                .range_is_fetched(start + year * 9, start + year * 10)
                .unwrap()
        );
    }

    #[tokio::test]
    async fn debug_log_counts_the_cache_before_and_after_a_gap() {
        let directory = tempfile::tempdir().unwrap();
        let cache = Cache::open(directory.path().join("cache.db")).unwrap();
        let loader = RangeLoader::new(Arc::new(MockBackend::seeded()), cache);
        let (subscriber, buffer) = capturing_subscriber("carl::range=debug");
        let guard = tracing::subscriber::set_default(subscriber);
        loader
            .refresh_range(request(
                Utc::now() - chrono::Duration::days(7),
                Utc::now() + chrono::Duration::days(7),
            ))
            .await
            .unwrap();
        drop(guard);
        let log = String::from_utf8(buffer.lock().unwrap().clone()).unwrap();
        assert!(log.contains("cache_before=Some(0)"), "{log}");
        assert!(
            log.lines().any(|line| line.contains("phase=\"cache\"")
                && line.contains("cache_after=Some(")
                && line.contains("fetched_range_recorded=true")),
            "{log}"
        );
        assert!(!log.contains("pipeline event"), "{log}");
    }
}
