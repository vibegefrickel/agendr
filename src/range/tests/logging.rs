use super::*;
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

/// A subscriber with the `AGENDR_LOG` directives, and the buffer that gets its log text.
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

/// Runs `log` under the `AGENDR_LOG` directives and returns what the log file gets.
fn captured_log(directives: &str, log: impl FnOnce()) -> String {
    let (subscriber, buffer) = capturing_subscriber(directives);
    tracing::subscriber::with_default(subscriber, log);
    String::from_utf8(buffer.lock().unwrap().clone()).unwrap()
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
    let log = captured_log("agendr::range[pipeline{date=2026-10-17}]=trace", || {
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
    let log = captured_log("agendr::range=trace", || log_both_phases(&events));
    assert!(log.contains("identity duplicate occurrence"), "{log}");
    assert!(
        log.contains("Selected day") && log.contains("Other day"),
        "{log}"
    );
}

#[tokio::test]
async fn a_date_directive_alone_logs_the_events_of_both_load_phases() {
    let backend = Arc::new(MockBackend::seeded());
    let start = Timestamp::now() - SignedDuration::from_hours(7 * 24);
    let end = Timestamp::now() + SignedDuration::from_hours(7 * 24);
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
        "agendr::range[pipeline{{date={}}}]=trace",
        crate::model::instant::utc_datetime(selected.start).date()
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

#[tokio::test]
async fn debug_log_counts_the_cache_before_and_after_a_gap() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let loader = RangeLoader::new(Arc::new(MockBackend::seeded()), cache);
    let (subscriber, buffer) = capturing_subscriber("agendr::range=debug");
    let guard = tracing::subscriber::set_default(subscriber);
    loader
        .refresh_range(request(
            Timestamp::now() - SignedDuration::from_hours(7 * 24),
            Timestamp::now() + SignedDuration::from_hours(7 * 24),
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
