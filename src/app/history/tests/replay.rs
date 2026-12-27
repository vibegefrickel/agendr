use super::*;

#[tokio::test]
async fn read_only_history_is_retained_without_dispatching_an_inverse() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let command = app
        .execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target: EventMoveTarget::Timed {
                start: event.start + SignedDuration::from_hours(1),
                end: event.end + SignedDuration::from_hours(1),
            },
        })
        .unwrap();
    let session = dispatch_session(&mut app, command);
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: event.id.clone(),
            before_interval: (event.start, event.end),
            after_interval: (
                event.start + SignedDuration::from_hours(1),
                event.end + SignedDuration::from_hours(1),
            ),
            recurrence_scope: None,
        },
    });

    app.snapshot
        .calendars
        .iter_mut()
        .find(|calendar| calendar.id == event.calendar_id)
        .unwrap()
        .is_writable = false;
    assert!(app.execute_action(UserAction::Undo).is_none());
    assert_eq!(
        app.undo_stack.len(),
        1,
        "permission failures retain history"
    );
    assert_eq!(status_text(&app), Some("This calendar is read-only"));
}

#[tokio::test]
async fn the_record_of_a_gone_event_leaves_the_stack_after_the_snapshot() {
    let (mut app, _) = app_with_mock_events().await;
    let first = snapshot_event(&app, "mock-review");
    let session = move_one_hour_later(&mut app, &first);
    app.apply_update(moved_one_hour_later(session, &first));
    let second = snapshot_event(&app, "mock-gym");
    let session = move_one_hour_later(&mut app, &second);
    app.apply_update(moved_one_hour_later(session, &second));
    assert_eq!(app.undo_stack.len(), 2);

    // Before the snapshot, the event can still arrive, so the record stays.
    let mut snapshot = app.snapshot.clone();
    snapshot
        .events
        .retain(|candidate| candidate.id != second.id);
    app.snapshot
        .events
        .retain(|candidate| candidate.id != second.id);
    assert!(app.execute_action(UserAction::Undo).is_none());
    assert_eq!(app.undo_stack.len(), 2);

    // After the snapshot, the event is gone for good. The record leaves, and the next undo runs.
    app.apply_update(WorkerUpdate::Snapshot(snapshot));
    assert!(app.execute_action(UserAction::Undo).is_none());
    assert_eq!(
        status_text(&app),
        Some("Provider state changed; event no longer exists")
    );
    assert_eq!(app.undo_stack.len(), 1);
    assert!(app.execute_action(UserAction::Undo).is_some());
}

#[tokio::test]
async fn undo_and_redo_keys_dispatch_the_existing_history_actions() {
    let (mut keyboard, _) = app_with_mock_events().await;
    let event = snapshot_event(&keyboard, "mock-review");
    let command = keyboard
        .execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target: EventMoveTarget::Timed {
                start: event.start + SignedDuration::from_hours(1),
                end: event.end + SignedDuration::from_hours(1),
            },
        })
        .unwrap();
    let session = dispatch_session(&mut keyboard, command);
    keyboard.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: event.id.clone(),
            before_interval: (event.start, event.end),
            after_interval: (
                event.start + SignedDuration::from_hours(1),
                event.end + SignedDuration::from_hours(1),
            ),
            recurrence_scope: None,
        },
    });
    let undo = keyboard.handle_key(key('u'));
    assert!(matches!(
        undo.as_ref(),
        Some(AppCommand::Event(EventMutation::Update {
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            ..
        }))
    ));
    let session = dispatch_session(&mut keyboard, undo.unwrap());
    keyboard.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: event.id.clone(),
            before_interval: (
                event.start + SignedDuration::from_hours(1),
                event.end + SignedDuration::from_hours(1),
            ),
            after_interval: (event.start, event.end),
            recurrence_scope: None,
        },
    });
    assert!(matches!(
        keyboard.handle_key(KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL)),
        Some(AppCommand::Event(EventMutation::Update {
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            ..
        }))
    ));
}

#[tokio::test]
async fn undo_controls_explain_unavailable_and_recurring_history_states() {
    let (mut app, _) = app_with_mock_events().await;
    assert_eq!(app.history_available_reason(true), Some("Nothing to undo"));
    assert_eq!(app.history_available_reason(false), Some("Nothing to redo"));
    assert!(app.handle_key(key('u')).is_none());
    assert_eq!(status_text(&app), Some("Nothing to undo"));

    let recurring = snapshot_event(&app, "mock-standup");
    let update = EventMutation::Update {
        event: App::reversible_event_draft(&recurring, Some(recurring.id.clone()), false)
            .unwrap()
            .draft,
        span: EventSpan::FutureEvents,
        recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
        alarms: AlarmMutation::Preserve,
        time_mutation: EventTimeMutation::ReplaceLegacy,
    };
    let session = dispatch_session(&mut app, update);
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: recurring.id,
            before_interval: (recurring.start, recurring.end),
            after_interval: (recurring.start, recurring.end),
            recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
        },
    });
    assert_eq!(
        app.history_available_reason(true),
        Some("Nothing to undo"),
        "recurring changes must stay excluded"
    );
}

#[tokio::test]
async fn undo_of_an_event_without_provider_identity_explains_and_keeps_the_record() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let session = move_one_hour_later(&mut app, &event);
    app.apply_update(moved_one_hour_later(session, &event));
    let provider_id = app
        .snapshot
        .events
        .iter_mut()
        .find(|candidate| candidate.id == event.id)
        .unwrap()
        .provider_id
        .take();

    assert!(app.execute_action(UserAction::Undo).is_none());
    assert_eq!(
        app.undo_stack.len(),
        1,
        "the record must wait for a refresh"
    );
    assert_eq!(
        status_text(&app),
        Some("Event has no provider identity yet. Refresh and try again")
    );

    app.snapshot
        .events
        .iter_mut()
        .find(|candidate| candidate.id == event.id)
        .unwrap()
        .provider_id = provider_id;
    assert!(matches!(
        app.execute_action(UserAction::Undo),
        Some(AppCommand::Event(EventMutation::Update { .. }))
    ));
}

#[tokio::test]
async fn the_redo_of_an_undone_delete_targets_the_restored_event() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let session = dispatch_session(
        &mut app,
        EventMutation::Delete {
            event_id: event.id.clone(),
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
        },
    );
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Deleted {
            event_id: event.id.clone(),
            interval: (event.start, event.end),
            recurrence_scope: None,
        },
    });
    app.snapshot
        .events
        .retain(|candidate| candidate.id != event.id);
    assert!(matches!(
        app.undo_stack.last(),
        Some(UndoRecord::Deleted {
            restored_event_id: None,
            ..
        })
    ));

    let Some(AppCommand::Event(create @ EventMutation::Create { .. })) =
        app.execute_action(UserAction::Undo)
    else {
        panic!("the undo of a delete must create the event again");
    };
    let session = dispatch_session(&mut app, create);
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Created {
            event_id: "mock-review-restored".into(),
            interval: (event.start, event.end),
        },
    });
    // The record takes the identity of the restored event from the reply.
    assert!(matches!(
        app.redo_stack.last(),
        Some(UndoRecord::Deleted {
            restored_event_id: Some(id),
            ..
        }) if id == "mock-review-restored"
    ));

    // Before the refresh that brings the restored event, the redo has no target.
    assert!(app.execute_action(UserAction::Redo).is_none());
    assert_eq!(
        status_text(&app),
        Some("Provider state changed; event no longer exists")
    );

    let mut restored = event.clone();
    restored.id = "mock-review-restored".into();
    app.snapshot.events.push(restored);
    let Some(AppCommand::Event(EventMutation::Delete { event_id, .. })) =
        app.execute_action(UserAction::Redo)
    else {
        panic!("the redo of a delete must delete the restored event");
    };
    assert_eq!(event_id, "mock-review-restored");
}

#[tokio::test]
async fn a_second_undo_waits_for_the_reply_of_the_first() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let session = move_one_hour_later(&mut app, &event);
    app.apply_update(moved_one_hour_later(session, &event));

    let undo = app
        .execute_action(UserAction::Undo)
        .expect("a confirmed move must be reversible");
    // The record stays staged until the dispatch and pending until the reply.
    assert!(app.execute_action(UserAction::Undo).is_none());
    assert_eq!(
        status_text(&app),
        Some("A calendar change is still in progress")
    );
    app.clear_status();
    dispatch_session(&mut app, undo);
    assert!(app.execute_action(UserAction::Redo).is_none());
    assert_eq!(
        status_text(&app),
        Some("A calendar change is still in progress")
    );
    assert_eq!(
        app.history_available_reason(false),
        Some("A calendar change is still in progress")
    );
}

#[tokio::test]
async fn an_undo_keeps_the_fields_that_another_device_changed() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let session = move_one_hour_later(&mut app, &event);
    app.apply_update(moved_one_hour_later(session, &event));

    // The phone adds notes to the moved event, and the snapshot brings them.
    let mut snapshot = app.snapshot.clone();
    let row = snapshot
        .events
        .iter_mut()
        .find(|row| row.id == event.id)
        .unwrap();
    row.start += SignedDuration::from_hours(1);
    row.end += SignedDuration::from_hours(1);
    row.notes = "Bring slides".into();
    app.apply_update(WorkerUpdate::Snapshot(snapshot));

    let Some(AppCommand::Event(EventMutation::Update {
        event: draft,
        alarms,
        time_mutation,
        ..
    })) = app.execute_action(UserAction::Undo)
    else {
        panic!("the undo of a move must update the event");
    };
    assert_eq!(draft.notes, "Bring slides");
    assert_eq!(draft.time.as_timed_range(), Some((event.start, event.end)));
    assert_eq!(time_mutation, EventTimeMutation::ReplaceLegacy);
    assert_eq!(alarms, AlarmMutation::Preserve);
}

/// Gives the provider reply of an update that kept the interval of `event`.
fn updated_in_place(session: u64, event: &Event) -> WorkerUpdate {
    WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: event.id.clone(),
            before_interval: (event.start, event.end),
            after_interval: (event.start, event.end),
            recurrence_scope: None,
        },
    }
}

#[tokio::test]
async fn the_undo_and_the_redo_of_a_zone_only_change_write_the_zone() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let before = App::reversible_event_draft(&event, Some(event.id.clone()), false).unwrap();
    let mut draft = before.draft.clone();
    draft.time_zone = "Asia/Tokyo".into();
    assert_ne!(before.draft.time_zone, draft.time_zone);
    let session = dispatch_session(
        &mut app,
        EventMutation::Update {
            event: draft,
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            alarms: AlarmMutation::Preserve,
            time_mutation: EventTimeMutation::ReplaceLegacy,
        },
    );
    app.apply_update(updated_in_place(session, &event));

    // The helper writes the zone only with a time mutation that is not `Preserve`.
    let Some(AppCommand::Event(
        undo @ EventMutation::Update {
            time_mutation: EventTimeMutation::ReplaceLegacy,
            ..
        },
    )) = app.execute_action(UserAction::Undo)
    else {
        panic!("the undo of a zone change must replace the time");
    };
    let EventMutation::Update { event: undone, .. } = &undo else {
        unreachable!()
    };
    assert_eq!(undone.time_zone, before.draft.time_zone);
    assert_eq!(undone.time.as_timed_range(), Some((event.start, event.end)));
    let session = dispatch_session(&mut app, undo);
    app.apply_update(updated_in_place(session, &event));

    let Some(AppCommand::Event(EventMutation::Update {
        event: redone,
        time_mutation: EventTimeMutation::ReplaceLegacy,
        ..
    })) = app.execute_action(UserAction::Redo)
    else {
        panic!("the redo of a zone change must replace the time");
    };
    assert_eq!(redone.time_zone, "Asia/Tokyo");
}

#[tokio::test]
async fn the_undo_of_a_zone_change_keeps_a_move_from_another_device() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let before = App::reversible_event_draft(&event, Some(event.id.clone()), false).unwrap();
    let mut draft = before.draft.clone();
    draft.time_zone = "Asia/Tokyo".into();
    let session = dispatch_session(
        &mut app,
        EventMutation::Update {
            event: draft,
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            alarms: AlarmMutation::Preserve,
            time_mutation: EventTimeMutation::ReplaceLegacy,
        },
    );
    app.apply_update(updated_in_place(session, &event));

    // The phone moves the event one hour later, and the snapshot brings the move.
    let mut snapshot = app.snapshot.clone();
    let row = snapshot
        .events
        .iter_mut()
        .find(|row| row.id == event.id)
        .unwrap();
    row.start += SignedDuration::from_hours(1);
    row.end += SignedDuration::from_hours(1);
    row.time_zone = "Asia/Tokyo".into();
    app.apply_update(WorkerUpdate::Snapshot(snapshot));

    let Some(AppCommand::Event(EventMutation::Update {
        event: undone,
        time_mutation,
        ..
    })) = app.execute_action(UserAction::Undo)
    else {
        panic!("the undo of a zone change must update the event");
    };
    assert_eq!(time_mutation, EventTimeMutation::ReplaceLegacy);
    assert_eq!(undone.time_zone, before.draft.time_zone);
    assert_eq!(
        undone.time.as_timed_range(),
        Some((
            event.start + SignedDuration::from_hours(1),
            event.end + SignedDuration::from_hours(1)
        ))
    );
}
