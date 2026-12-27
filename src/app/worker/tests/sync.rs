use super::*;
use crate::model::instant;

/// Views a range outside a one-day window and waits for `ticks` periodic refreshes. Then it
/// deletes the event in the store and waits until the snapshot drops it.
async fn store_change_after_a_view(refresh_seconds: u64, ticks: usize) {
    let backend = Arc::new(crate::backend::MockBackend::seeded());
    let late = event_in_three_years(&backend).await;
    backend.set_events_for_test(vec![late.clone()]);
    let (cache, _directory) = temp_cache();
    let (commands, mut updates, _worker) = spawn_worker(
        Arc::<crate::backend::MockBackend>::clone(&backend),
        cache.clone(),
        Clock::System,
        refresh_seconds,
        1,
        1,
    );
    wait_for_snapshot(&mut updates, |_| true, "initial snapshot must load").await;
    let (start, end) = (
        late.start - SignedDuration::from_hours(24),
        late.start + SignedDuration::from_hours(24),
    );
    commands.send_or_drop(WorkerCommand::EnsureRange(RangeRequest {
        id: 1,
        start,
        end,
        all_day_range: None,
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
    let (cache, _directory) = temp_cache();
    let (start, end) = (
        late.start - SignedDuration::from_hours(24),
        late.start + SignedDuration::from_hours(24),
    );
    cache
        .replace_events(start, end, std::slice::from_ref(&late))
        .unwrap();
    let (commands, mut updates, _worker) = spawn_worker(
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
    // Search reads every row, so a kept row shows an event that another device deleted.
    assert!(cache.event(&late.id).unwrap().is_none());
    drop(commands);
}

#[tokio::test]
async fn future_events_refresh_reconciles_only_loaded_suffix_segments() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut source = backend
        .events(
            Timestamp::now() - SignedDuration::from_hours(24),
            Timestamp::now() + SignedDuration::from_hours(24),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == "mock-standup")
        .unwrap();
    let start = source.start;
    let start_date = instant::utc_datetime(start).date();
    source.all_day = true;
    source.all_day_start_date = Some(start_date);
    source.all_day_end_date_exclusive = Some(start_date + 1.day());
    let occurrence = |id: &str, day: i64| {
        let mut event = source.clone();
        event.id = id.into();
        event.start = start + SignedDuration::from_hours(24 * day);
        event.end = event.start + SignedDuration::from_hours(24);
        event.all_day_start_date = Some(start_date + SignedDuration::from_hours(24 * day));
        event.all_day_end_date_exclusive =
            Some(start_date + SignedDuration::from_hours(24 * (day + 1)));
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

    let (cache, _dir) = temp_cache();
    cache.save_calendars(&calendars).unwrap();
    // The cache holds two loaded segments with a one-day gap. The second segment shows that a
    // FutureEvents refresh covers the ranges after the occurrence and does not load the gap.
    cache
        .replace_events(
            start,
            start + SignedDuration::from_hours(4 * 24),
            &original[..4],
        )
        .unwrap();
    cache
        .replace_events(
            start + SignedDuration::from_hours(5 * 24),
            start + SignedDuration::from_hours(6 * 24),
            &original[4..],
        )
        .unwrap();
    let (updates, mut receiver) = mpsc::unbounded_channel();
    let effect = MutationEffect::Updated {
        event_id: "B3".into(),
        before_interval: (original[2].start, original[2].end),
        after_interval: (
            start + SignedDuration::from_hours(2 * 24),
            start + SignedDuration::from_hours(2 * 24) + SignedDuration::from_mins(30),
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
            .range_is_fetched(
                start + SignedDuration::from_hours(4 * 24),
                start + SignedDuration::from_hours(5 * 24)
            )
            .unwrap()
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
            ["agendr opens only http, https and mailto links"],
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
        "Status(\"agendr requires access to macOS calendars.\")"
    );
    assert!(
        updates.iter().any(|update| update.starts_with("Snapshot(")),
        "{updates:?}"
    );
    // The test backend always fails the capabilities and the sources. Only that error appears.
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
    let (cache, _directory) = temp_cache();
    let (updates, mut receiver) = mpsc::unbounded_channel();
    let start: Timestamp = "2026-09-10T08:00:00Z".parse().unwrap();
    let request = RangeRequest {
        id: 7,
        start,
        end: start + SignedDuration::from_hours(24),
        all_day_range: None,
    };
    for force_refresh in [false, true] {
        load_visible_range(&backend, &cache, &updates, request, force_refresh).await;
        // A gap load sends the snapshot. The failed refresh changed no row and sends none.
        let snapshot = (!force_refresh).then(|| "Snapshot([])".to_owned());
        let expected = std::iter::once("RangeStarted(7)".to_owned())
            .chain(snapshot)
            .chain(std::iter::once(
                "RangeFailed(7, \"Could not load requested range: calendar service is \
                 unavailable: events test failure\")"
                    .to_owned(),
            ))
            .collect::<Vec<_>>();
        assert_eq!(
            describe(&drain_updates(&mut receiver)),
            expected,
            "force_refresh {force_refresh}"
        );
    }
}

#[tokio::test]
async fn a_covered_visible_range_sends_range_loaded_without_a_snapshot() {
    let backend: Arc<dyn CalendarBackend> = Arc::new(FailingMetadataBackend {
        fail_events: true,
        ..FailingMetadataBackend::new(false)
    });
    let (cache, _directory) = temp_cache();
    let start: Timestamp = "2026-09-10T08:00:00Z".parse().unwrap();
    let end = start + SignedDuration::from_hours(24);
    cache.replace_events(start, end, &[]).unwrap();
    let (updates, mut receiver) = mpsc::unbounded_channel();
    let request = RangeRequest {
        id: 9,
        start,
        end,
        all_day_range: None,
    };
    load_visible_range(&backend, &cache, &updates, request, false).await;
    assert_eq!(
        describe(&drain_updates(&mut receiver)),
        ["RangeStarted(9)".to_owned(), "RangeLoaded(9)".to_owned()]
    );
}

#[tokio::test]
async fn a_failed_first_gap_still_sends_the_snapshot_of_the_later_gap_before_the_failure() {
    let start: Timestamp = "2030-01-07T00:00:00Z".parse().unwrap();
    let day = SignedDuration::from_hours(24);
    let backend: Arc<dyn CalendarBackend> = Arc::new(FailingMetadataBackend {
        fail_events_before: Some(start + day),
        ..FailingMetadataBackend::new(false)
    });
    let (cache, _directory) = temp_cache();
    // The middle day is cached, so the request has a gap before it and a gap after it.
    cache
        .replace_events(start + day, start + day * 2, &[])
        .unwrap();
    let (updates, mut receiver) = mpsc::unbounded_channel();
    let request = RangeRequest {
        id: 8,
        start,
        end: start + day * 3,
        all_day_range: None,
    };
    load_visible_range(&backend, &cache, &updates, request, false).await;
    let sent = describe(&drain_updates(&mut receiver));
    assert_eq!(sent.len(), 3, "{sent:?}");
    assert_eq!(sent[1], "Snapshot([])");
    assert!(sent[2].starts_with("RangeFailed(8,"), "{sent:?}");
    assert!(
        cache
            .range_is_fetched(start + day * 2, start + day * 3)
            .unwrap()
    );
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
async fn the_refresh_command_loads_the_cache_window_again() {
    let (worker, mut receiver, _directory) = failing_metadata_worker(false);
    worker.synchronize(OutsideCoverage::Forget).await;
    drain_updates(&mut receiver);
    // A row that the store does not hold, so that the refresh changes the cache window.
    let soon = Timestamp::now() + SignedDuration::from_hours(1);
    let gone = Event {
        start: soon,
        end: soon + SignedDuration::from_hours(1),
        ..event_in_three_years(&crate::backend::MockBackend::seeded()).await
    };
    worker
        .cache
        .replace_events(soon, soon + SignedDuration::from_hours(1), &[gone])
        .unwrap();
    worker.handle_command(WorkerCommand::Refresh).await;
    let updates = drain_updates(&mut receiver);
    assert!(matches!(updates.first(), Some(WorkerUpdate::Syncing(true))));
    assert!(
        updates
            .iter()
            .any(|update| matches!(update, WorkerUpdate::Snapshot(_))),
        "a refresh sends the window again"
    );
    assert!(matches!(updates.last(), Some(WorkerUpdate::Syncing(false))));
}

#[tokio::test]
async fn future_events_move_to_an_earlier_time_refreshes_the_new_slot() {
    let backend = crate::backend::MockBackend::seeded();
    let mut moved = event_in_three_years(&backend).await;
    let old_start = moved.start;
    moved.start = old_start - SignedDuration::from_hours(48);
    moved.end = moved.start + SignedDuration::from_hours(1);
    backend.set_events_for_test(vec![moved.clone()]);
    let (cache, _directory) = temp_cache();
    cache
        .replace_events(
            old_start - SignedDuration::from_hours(72),
            old_start + SignedDuration::from_hours(72),
            &[],
        )
        .unwrap();
    let (updates, _receiver) = mpsc::unbounded_channel();
    let effect = MutationEffect::Updated {
        event_id: moved.id.clone(),
        before_interval: (old_start, old_start + SignedDuration::from_hours(1)),
        after_interval: (moved.start, moved.end),
        recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
    };
    let backend: Arc<dyn CalendarBackend> = Arc::new(backend);

    refresh_mutation_effect(&backend, &cache, &updates, &effect).await;

    assert!(
        cache.event(&moved.id).unwrap().is_some(),
        "the refresh must cover the earlier slot of the moved series"
    );
}

#[tokio::test]
async fn a_failed_startup_sync_still_forgets_the_coverage_outside_the_window() {
    let (worker, _receiver, _directory) = worker_on(FailingMetadataBackend {
        fail_events: true,
        ..FailingMetadataBackend::new(false)
    });
    let late = Timestamp::now() + SignedDuration::from_hours(24 * (3 * 365));
    let (start, end) = (late, late + SignedDuration::from_hours(24));
    worker.cache.replace_events(start, end, &[]).unwrap();

    worker.synchronize(OutsideCoverage::Forget).await;

    assert!(!worker.cache.range_is_fetched(start, end).unwrap());
}

/// Counts the snapshots in `updates`.
fn snapshot_count(updates: &[WorkerUpdate]) -> usize {
    updates
        .iter()
        .filter(|update| matches!(update, WorkerUpdate::Snapshot(_)))
        .count()
}

/// Remembers `[start, end)` as the visible range of the UI.
fn view(worker: &WorkerTask, start: Timestamp, end: Timestamp) {
    worker.remember_visible_range(RangeRequest {
        id: 1,
        start,
        end,
        all_day_range: None,
    });
}

#[tokio::test]
async fn a_refetch_sends_one_snapshot_for_the_released_ranges_in_the_visible_range_only() {
    let (worker, mut receiver, _directory) = failing_metadata_worker(false);
    let late = Timestamp::now() + SignedDuration::from_hours(24 * (3 * 365));
    let stale = event_in_three_years(&crate::backend::MockBackend::seeded()).await;
    for offset in [0, 240, 720] {
        let start = late + SignedDuration::from_hours(offset);
        // A row that the store no longer holds, so that the refetch changes the cache.
        let gone = Event {
            id: format!("gone-{offset}"),
            start: start + SignedDuration::from_hours(1),
            end: start + SignedDuration::from_hours(2),
            ..stale.clone()
        };
        worker
            .cache
            .replace_events(start, start + SignedDuration::from_hours(24), &[gone])
            .unwrap();
    }
    view(&worker, late, late + SignedDuration::from_hours(264));

    worker.synchronize(OutsideCoverage::Refetch).await;

    // One snapshot for the window and one for both released ranges in the visible range.
    assert_eq!(snapshot_count(&drain_updates(&mut receiver)), 2);
    // The range outside the visible range loses its coverage and its row, so search does not
    // find an event that the store deleted.
    let far = late + SignedDuration::from_hours(720);
    assert!(
        !worker
            .cache
            .range_is_fetched(far, far + SignedDuration::from_hours(24))
            .unwrap()
    );
    let ids = worker
        .cache
        .load_snapshot()
        .unwrap()
        .events
        .into_iter()
        .map(|event| event.id)
        .filter(|id| id.starts_with("gone-"))
        .collect::<Vec<_>>();
    assert_eq!(ids, Vec::<String>::new());
}

#[tokio::test]
async fn a_failed_window_chunk_still_refetches_the_released_ranges() {
    let late = Timestamp::now() + SignedDuration::from_hours(24 * (3 * 365));
    let (worker, mut receiver, _directory) = worker_on(FailingMetadataBackend {
        fail_events_before: Some(late - SignedDuration::from_hours(24)),
        ..FailingMetadataBackend::new(false)
    });
    let end = late + SignedDuration::from_hours(24);
    // A row that the store no longer holds, so that the refetch changes the cache.
    let gone = Event {
        start: late + SignedDuration::from_hours(1),
        end: late + SignedDuration::from_hours(2),
        ..event_in_three_years(&crate::backend::MockBackend::seeded()).await
    };
    worker.cache.replace_events(late, end, &[gone]).unwrap();
    view(&worker, late, end);

    worker.synchronize(OutsideCoverage::Refetch).await;

    let updates = drain_updates(&mut receiver);
    assert_eq!(snapshot_count(&updates), 2);
    assert!(
        updates
            .iter()
            .any(|update| matches!(update, WorkerUpdate::Error(error) if error.contains("events test failure"))),
        "the window error must stay"
    );
    assert!(worker.cache.range_is_fetched(late, end).unwrap());
}

#[tokio::test]
async fn a_periodic_refresh_sends_a_snapshot_only_after_a_store_change() {
    let mock = crate::backend::MockBackend::seeded();
    let base = event_in_three_years(&mock).await;
    // The test worker keeps a window of one day before and after now.
    let soon = Timestamp::now() + SignedDuration::from_hours(1);
    let at = |id: &str, hours: i64| Event {
        id: id.into(),
        start: soon + SignedDuration::from_hours(hours),
        end: soon + SignedDuration::from_hours(hours + 1),
        ..base.clone()
    };
    let (kept, changed) = (at("kept", 0), at("changed", 2));
    mock.set_events_for_test(vec![kept.clone(), changed.clone()]);
    let (worker, mut receiver, _directory) = worker_on(FailingMetadataBackend {
        inner: mock.clone(),
        ..FailingMetadataBackend::new(false)
    });
    let snapshots = |receiver: &mut mpsc::UnboundedReceiver<WorkerUpdate>| {
        drain_updates(receiver)
            .into_iter()
            .filter_map(|update| match update {
                WorkerUpdate::Snapshot(snapshot) => Some(
                    snapshot
                        .events
                        .into_iter()
                        .map(|event| format!("{}={}", event.id, event.title))
                        .collect::<Vec<_>>(),
                ),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let title = base.title.clone();
    worker.synchronize(OutsideCoverage::Keep).await;
    worker.synchronize(OutsideCoverage::Keep).await;
    assert_eq!(
        snapshots(&mut receiver),
        [[format!("kept={title}"), format!("changed={title}")]]
    );

    worker.synchronize(OutsideCoverage::Keep).await;
    assert_eq!(snapshots(&mut receiver), Vec::<Vec<String>>::new());

    let renamed = Event {
        title: "Renamed".into(),
        ..changed
    };
    mock.set_events_for_test(vec![kept.clone(), renamed]);
    worker.synchronize(OutsideCoverage::Keep).await;
    assert_eq!(
        snapshots(&mut receiver),
        [[format!("kept={title}"), "changed=Renamed".to_owned()]]
    );

    mock.set_events_for_test(vec![kept]);
    worker.synchronize(OutsideCoverage::Keep).await;
    assert_eq!(snapshots(&mut receiver), [[format!("kept={title}")]]);
}

#[tokio::test]
async fn a_refresh_without_a_change_sends_synced_instead_of_a_snapshot() {
    let mock = crate::backend::MockBackend::seeded();
    let base = event_in_three_years(&mock).await;
    let soon = Timestamp::now() + SignedDuration::from_hours(1);
    let event = Event {
        id: "kept".into(),
        start: soon,
        end: soon + SignedDuration::from_hours(1),
        ..base
    };
    mock.set_events_for_test(vec![event.clone()]);
    let (worker, mut receiver, _directory) = worker_on(FailingMetadataBackend {
        inner: mock.clone(),
        ..FailingMetadataBackend::new(false)
    });
    let kinds = |receiver: &mut mpsc::UnboundedReceiver<WorkerUpdate>| {
        drain_updates(receiver)
            .into_iter()
            .filter_map(|update| match update {
                WorkerUpdate::Snapshot(_) => Some("snapshot"),
                WorkerUpdate::Synced => Some("synced"),
                _ => None,
            })
            .collect::<Vec<_>>()
    };

    worker.synchronize(OutsideCoverage::Keep).await;
    assert_eq!(kinds(&mut receiver), ["snapshot"]);

    worker.synchronize(OutsideCoverage::Keep).await;
    assert_eq!(kinds(&mut receiver), ["synced"]);

    mock.set_events_for_test(vec![Event {
        title: "Renamed".into(),
        ..event
    }]);
    worker.synchronize(OutsideCoverage::Keep).await;
    assert_eq!(kinds(&mut receiver), ["snapshot"]);
}

#[tokio::test]
async fn waiting_range_loads_run_only_the_last_range_and_keep_a_change_after_them() {
    let range = |id| {
        let start = fixed_now() + SignedDuration::from_hours(24 * 400 * i64::try_from(id).unwrap());
        WorkerCommand::EnsureRange(RangeRequest {
            id,
            start,
            end: start + SignedDuration::from_hours(24),
            all_day_range: None,
        })
    };
    let create = WorkerCommand::MutateEvent {
        session: 9,
        mutation: Box::new(EventMutation::Create {
            event: new_draft("Saved behind the moves"),
        }),
    };

    let (updates, _backend) = run_until_shutdown(vec![range(1), range(2), create, range(3)]).await;

    let started = updates
        .iter()
        .filter_map(|update| match update {
            WorkerUpdate::RangeStarted(id) => Some(*id),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(started, [3]);
    assert!(
        updates
            .iter()
            .any(|update| matches!(update, WorkerUpdate::MutationSucceeded { session: 9, .. }))
    );
}

/// A range request with `id` for the day `day` days after the fixed instant.
fn range_on(id: u64, day: i64) -> RangeRequest {
    let start = fixed_now() + SignedDuration::from_hours(24 * day);
    RangeRequest {
        id,
        start,
        end: start + SignedDuration::from_hours(24),
        all_day_range: None,
    }
}

/// Runs `skip_stale_ranges` on the first command with the others waiting behind it.
fn skipped(first: WorkerCommand, waiting: Vec<WorkerCommand>) -> Vec<WorkerCommand> {
    let (sender, mut receiver) = mpsc::unbounded_channel();
    for command in waiting {
        sender.send_or_drop(command);
    }
    skip_stale_ranges(first, &mut receiver)
}

#[test]
fn a_later_range_load_skips_a_waiting_retry_of_another_range() {
    let commands = skipped(
        WorkerCommand::EnsureRange(range_on(1, 0)),
        vec![
            WorkerCommand::RefreshRange(range_on(2, 1)),
            WorkerCommand::EnsureRange(range_on(3, 2)),
        ],
    );
    assert!(matches!(
        commands.as_slice(),
        [WorkerCommand::EnsureRange(request)] if *request == range_on(3, 2)
    ));
}

#[test]
fn a_later_load_of_the_same_range_keeps_the_waiting_retry() {
    let commands = skipped(
        WorkerCommand::RefreshRange(range_on(4, 0)),
        vec![WorkerCommand::EnsureRange(range_on(5, 0))],
    );
    assert!(matches!(
        commands.as_slice(),
        [WorkerCommand::RefreshRange(request)] if *request == range_on(5, 0)
    ));
}
