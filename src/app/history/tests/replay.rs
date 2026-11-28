use super::*;

#[tokio::test]
async fn stale_or_read_only_history_is_retained_without_dispatching_an_inverse() {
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
        .events
        .retain(|candidate| candidate.id != event.id);
    assert!(app.execute_action(UserAction::Undo).is_none());
    assert_eq!(app.undo_stack.len(), 1, "stale history must not be popped");
    assert_eq!(
        status_text(&app),
        Some("Provider state changed; event no longer exists")
    );

    app.snapshot.events.push(event.clone());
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
async fn undo_shortcut_and_palette_dispatch_the_existing_history_actions() {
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

    let (mut palette, _) = app_with_mock_events().await;
    let command = palette
        .execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target: EventMoveTarget::Timed {
                start: event.start + SignedDuration::from_hours(1),
                end: event.end + SignedDuration::from_hours(1),
            },
        })
        .unwrap();
    let session = dispatch_session(&mut palette, command);
    palette.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: event.id,
            before_interval: (event.start, event.end),
            after_interval: (
                event.start + SignedDuration::from_hours(1),
                event.end + SignedDuration::from_hours(1),
            ),
            recurrence_scope: None,
        },
    });
    let undo_entry = palette
        .palette_entries()
        .into_iter()
        .find(|entry| entry.command == PaletteCommand::Undo)
        .unwrap();
    assert!(undo_entry.enabled());
    assert!(matches!(
        palette.execute_palette(PaletteCommand::Undo),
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
    let undo_entry = app
        .palette_entries()
        .into_iter()
        .find(|entry| entry.command == PaletteCommand::Undo)
        .unwrap();
    let redo_entry = app
        .palette_entries()
        .into_iter()
        .find(|entry| entry.command == PaletteCommand::Redo)
        .unwrap();
    assert!(!undo_entry.enabled());
    assert_eq!(undo_entry.unavailable_reason(), "Nothing to undo");
    assert!(!redo_entry.enabled());
    assert_eq!(redo_entry.unavailable_reason(), "Nothing to redo");
    assert!(app.handle_key(key('u')).is_none());
    assert_eq!(status_text(&app), Some("Nothing to undo"));
    app.enter_modal(Modal::Palette(QueryList {
        query: "undo".into(),
        ..QueryList::default()
    }));
    app.handle_palette(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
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
    let undo_entry = app
        .palette_entries()
        .into_iter()
        .find(|entry| entry.command == PaletteCommand::Undo)
        .unwrap();
    assert!(
        !undo_entry.enabled(),
        "recurring changes must stay excluded"
    );
    assert_eq!(undo_entry.unavailable_reason(), "Nothing to undo");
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
    // The record is staged until the dispatch, and pending until the reply.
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
    let redo_entry = app
        .palette_entries()
        .into_iter()
        .find(|entry| entry.command == PaletteCommand::Redo)
        .unwrap();
    assert!(!redo_entry.enabled());
    assert_eq!(
        redo_entry.unavailable_reason(),
        "A calendar change is still in progress"
    );
}
