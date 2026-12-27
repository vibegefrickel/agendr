use super::*;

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
            Timestamp::now() - SignedDuration::from_hours(24),
            Timestamp::now() + SignedDuration::from_hours(24),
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
            event.start = Timestamp::now() + SignedDuration::from_mins(10 + i64::from(index) * 30);
            event.end = event.start + SignedDuration::from_mins(20);
            event
        })
        .collect::<Vec<_>>();
    backend.set_events_for_test(provider_events[..4].to_vec());
    let (cache, _directory) = temp_cache();
    let (commands, mut updates, _worker) = spawn_worker(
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
    let mut draft = EventDraft::new_fixed("work".into(), Clock::System.today());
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

#[tokio::test]
async fn a_timed_out_create_says_that_its_result_is_unknown_and_loads_the_calendar() {
    let (worker, mut receiver, _directory) = worker_on(FailingMetadataBackend {
        change_error: Some(|| BackendError::Timeout("createEvent".into())),
        ..FailingMetadataBackend::new(false)
    });
    worker
        .handle_command(WorkerCommand::MutateEvent {
            session: 6,
            mutation: Box::new(EventMutation::Create {
                event: new_draft("Planning poker"),
            }),
        })
        .await;
    let updates = describe(&drain_updates(&mut receiver));
    // The helper can still save the event, so a plain failure would invite a duplicate.
    assert!(
        updates[1]
            .starts_with("MutationFailed { session: 6, error: \"The save has an unknown result"),
        "{updates:?}"
    );
    assert!(
        updates[2..]
            .iter()
            .any(|update| update.starts_with("Snapshot(")),
        "the refresh shows the real state: {updates:?}"
    );
}

/// Gives an update of the cached `event` to the new time `start` and one hour.
fn moved_update(event: &Event, start: Timestamp, occurrence: bool) -> EventMutation {
    let mut draft = new_draft(&event.title);
    draft.id.clone_from(&event.provider_id);
    draft.occurrence_id = occurrence.then(|| event.id.clone());
    draft.time = crate::model::EventTimeInput::Timed {
        start,
        end: start + SignedDuration::from_hours(1),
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
                review.start + SignedDuration::from_hours(3),
                review.end + SignedDuration::from_hours(3),
            ),
        ),
    ] {
        let start = review.start + SignedDuration::from_hours(if occurrence { 2 } else { 3 });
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
                after_interval: (start, start + SignedDuration::from_hours(1)),
                recurrence_scope: Some(RecurrenceMutationScope::ThisEvent),
            }
        );
        assert_eq!(
            describe(&updates[..1]),
            [format!("MutationSaving {{ session: {session} }}")]
        );
        // The worker refreshes the old and the new slot in one snapshot. It shows the event at
        // its new time.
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
        assert_eq!(refreshed, [Some(start)]);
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
fn cache_with_two_segments(start: Timestamp) -> (Cache, tempfile::TempDir) {
    let (cache, directory) = temp_cache();
    cache
        .replace_events(start, start + SignedDuration::from_hours(4 * 24), &[])
        .unwrap();
    cache
        .replace_events(
            start + SignedDuration::from_hours(5 * 24),
            start + SignedDuration::from_hours(6 * 24),
            &[],
        )
        .unwrap();
    (cache, directory)
}

/// Gives the loaded ranges of `cache` as pairs.
fn loaded_ranges(cache: &Cache, from: Timestamp) -> Vec<Interval> {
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
    let start: Timestamp = "2030-01-07T00:00:00Z".parse().unwrap();
    let backend: Arc<dyn CalendarBackend> = Arc::new(crate::backend::MockBackend::seeded());
    // The deleted occurrence ends 11 hours before the gap. A 24-hour margin reaches into it.
    let interval = (
        start + SignedDuration::from_hours(3 * 24) + SignedDuration::from_hours(12),
        start + SignedDuration::from_hours(3 * 24) + SignedDuration::from_hours(13),
    );
    // The cache still holds the deleted occurrence. Each refresh must remove it.
    let mut stale = event_in_three_years(&crate::backend::MockBackend::seeded()).await;
    "deleted".clone_into(&mut stale.id);
    (stale.start, stale.end) = interval;
    for (scope, expected) in [
        (
            Some(RecurrenceMutationScope::FutureEvents),
            vec![
                (start, start + SignedDuration::from_hours(4 * 24)),
                (
                    start + SignedDuration::from_hours(5 * 24),
                    start + SignedDuration::from_hours(6 * 24),
                ),
            ],
        ),
        (
            Some(RecurrenceMutationScope::ThisEvent),
            vec![
                (start, interval.1 + SignedDuration::from_hours(24)),
                (
                    start + SignedDuration::from_hours(5 * 24),
                    start + SignedDuration::from_hours(6 * 24),
                ),
            ],
        ),
    ] {
        let (cache, _directory) = cache_with_two_segments(start);
        cache
            .replace_events(
                start,
                start + SignedDuration::from_hours(4 * 24),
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
            loaded_ranges(&cache, start - SignedDuration::from_hours(10 * 24)),
            expected,
            "{scope:?}"
        );
        // The worker loads every range in one refresh and sends one snapshot.
        assert_eq!(
            describe(&drain_updates(&mut receiver)),
            ["Snapshot([])"],
            "{scope:?}"
        );
    }
}

#[tokio::test]
async fn a_future_events_refresh_without_readable_coverage_reports_it_and_loads_nothing() {
    let start: Timestamp = "2026-09-10T00:00:00Z".parse().unwrap();
    let backend: Arc<dyn CalendarBackend> = Arc::new(crate::backend::MockBackend::seeded());
    let (cache, directory) = cache_with_two_segments(start);
    drop_cache_table(&directory, "fetched_ranges");
    let (updates, mut receiver) = mpsc::unbounded_channel();
    let effect = MutationEffect::Deleted {
        event_id: "deleted".into(),
        interval: (start, start + SignedDuration::from_hours(1)),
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
async fn a_failed_range_refresh_after_a_save_reports_one_error() {
    let start: Timestamp = "2026-09-10T08:00:00Z".parse().unwrap();
    let backend: Arc<dyn CalendarBackend> = Arc::new(FailingMetadataBackend {
        fail_events: true,
        ..FailingMetadataBackend::new(false)
    });
    let (cache, _directory) = temp_cache();
    let (updates, mut receiver) = mpsc::unbounded_channel();
    let effect = MutationEffect::Updated {
        event_id: "moved".into(),
        before_interval: (start, start + SignedDuration::from_hours(1)),
        after_interval: (
            start + SignedDuration::from_hours(2 * 24),
            start + SignedDuration::from_hours(2 * 24) + SignedDuration::from_hours(1),
        ),
        recurrence_scope: None,
    };
    refresh_mutation_effect(&backend, &cache, &updates, &effect).await;
    let error = "Error(\"Event saved, but refreshing its range failed: calendar service is \
                 unavailable: events test failure\")";
    assert_eq!(
        describe(&drain_updates(&mut receiver)),
        ["Snapshot([])", error]
    );
}

#[tokio::test]
async fn a_failed_first_range_does_not_stop_the_later_ranges_of_a_future_events_refresh() {
    let start: Timestamp = "2030-01-07T00:00:00Z".parse().unwrap();
    let day = SignedDuration::from_hours(24);
    let (cache, _directory) = cache_with_two_segments(start);
    // The third range holds an occurrence that the refresh must remove.
    let mut stale = event_in_three_years(&crate::backend::MockBackend::seeded()).await;
    "stale".clone_into(&mut stale.id);
    (stale.start, stale.end) = (
        start + day * 7,
        start + day * 7 + SignedDuration::from_hours(1),
    );
    cache
        .replace_events(
            start + day * 7,
            start + day * 8,
            std::slice::from_ref(&stale),
        )
        .unwrap();
    // The helper fails on the first range only.
    let backend: Arc<dyn CalendarBackend> = Arc::new(FailingMetadataBackend {
        fail_events_before: Some(start + day),
        ..FailingMetadataBackend::new(false)
    });
    let (updates, mut receiver) = mpsc::unbounded_channel();
    let effect = MutationEffect::Deleted {
        event_id: "deleted".into(),
        interval: (start, start + SignedDuration::from_hours(1)),
        recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
    };
    refresh_mutation_effect(&backend, &cache, &updates, &effect).await;
    assert!(cache.event("stale").unwrap().is_none());
    let loaded = loaded_ranges(&cache, start - day);
    assert!(
        loaded.contains(&(start + day * 5, start + day * 6)),
        "{loaded:?}"
    );
    assert!(
        loaded.contains(&(start + day * 7, start + day * 8)),
        "{loaded:?}"
    );
    let error = "Error(\"Event saved, but refreshing its range failed: calendar service is \
                 unavailable: events test failure\")";
    assert_eq!(
        describe(&drain_updates(&mut receiver)),
        ["Snapshot([])", error]
    );
}

#[tokio::test]
async fn a_future_events_delete_without_later_coverage_refreshes_its_slot_with_the_margin() {
    let start: Timestamp = "2030-01-07T00:00:00Z".parse().unwrap();
    let backend: Arc<dyn CalendarBackend> = Arc::new(crate::backend::MockBackend::seeded());
    let (cache, _directory) = temp_cache();
    let (updates, mut receiver) = mpsc::unbounded_channel();
    let effect = MutationEffect::Deleted {
        event_id: "deleted".into(),
        interval: (start, start + SignedDuration::from_hours(1)),
        recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
    };
    refresh_mutation_effect(&backend, &cache, &updates, &effect).await;
    assert_eq!(
        loaded_ranges(&cache, start - SignedDuration::from_hours(10 * 24)),
        [(
            start - SignedDuration::from_hours(24),
            start + SignedDuration::from_hours(25)
        )]
    );
    assert_eq!(describe(&drain_updates(&mut receiver)), ["Snapshot([])"]);
}

#[tokio::test]
async fn a_change_that_waits_at_quit_reaches_the_calendar_before_the_worker_ends() {
    let create = WorkerCommand::MutateEvent {
        session: 7,
        mutation: Box::new(EventMutation::Create {
            event: new_draft("Saved at quit"),
        }),
    };

    let (updates, backend) = run_until_shutdown(vec![create]).await;

    assert!(
        updates
            .iter()
            .any(|update| matches!(update, WorkerUpdate::MutationSucceeded { session: 7, .. }))
    );
    let day_start = fixed_now() - SignedDuration::from_hours(24);
    let events = backend
        .events(day_start, day_start + SignedDuration::from_hours(72), &[])
        .await
        .unwrap();
    assert!(events.iter().any(|event| event.title == "Saved at quit"));
    // The worker dropped its backend, so that the helper ends on the end of its stdin.
    assert_eq!(Arc::strong_count(&backend), 1);
}
