use super::*;

#[tokio::test]
async fn undo_history_is_bounded() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let draft = App::reversible_event_draft(&event, None, true)
        .unwrap()
        .draft;
    for index in 0..=UNDO_HISTORY_LIMIT {
        let command = EventMutation::Create {
            event: draft.clone(),
        };
        let session = dispatch_session(&mut app, command);
        app.apply_update(WorkerUpdate::MutationSucceeded {
            session,
            effect: MutationEffect::Created {
                event_id: format!("history-{index}"),
                interval: (event.start, event.end),
            },
        });
    }
    assert_eq!(app.undo_stack.len(), UNDO_HISTORY_LIMIT);
    assert!(matches!(
        app.undo_stack.first(),
        Some(UndoRecord::Created {
            created_event_id,
            ..
        }) if created_event_id == "history-1"
    ));
}

#[tokio::test]
async fn pending_history_does_not_duplicate_and_new_successful_work_clears_redo() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let first = app
        .execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target: EventMoveTarget::Timed {
                start: event.start + SignedDuration::from_hours(1),
                end: event.end + SignedDuration::from_hours(1),
            },
        })
        .unwrap();
    let WorkerCommand::MutateEvent { session, mutation } = app.dispatch(first) else {
        panic!("a move is an event change");
    };
    // A second note for the change in flight must not stage a second record.
    app.note_dispatched_mutation(session, &mutation);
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
    assert_eq!(app.undo_stack.len(), 1, "one request creates one record");

    let undo = app.execute_action(UserAction::Undo).unwrap();
    let session = dispatch_session(&mut app, undo);
    app.apply_update(WorkerUpdate::MutationSucceeded {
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
    assert_eq!(app.redo_stack.len(), 1);

    let redo = app.execute_action(UserAction::Redo).unwrap();
    let session = dispatch_session(&mut app, redo);
    app.apply_update(WorkerUpdate::MutationFailed {
        session,
        error: "provider rejected redo".into(),
    });
    assert!(app.undo_stack.is_empty());
    assert_eq!(app.redo_stack.len(), 1, "failed redo must remain retryable");

    let second = app
        .execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target: EventMoveTarget::Timed {
                start: event.start + SignedDuration::from_hours(2),
                end: event.end + SignedDuration::from_hours(2),
            },
        })
        .unwrap();
    let session = dispatch_session(&mut app, second);
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: event.id,
            before_interval: (event.start, event.end),
            after_interval: (
                event.start + SignedDuration::from_hours(2),
                event.end + SignedDuration::from_hours(2),
            ),
            recurrence_scope: None,
        },
    });
    assert_eq!(app.undo_stack.len(), 1);
    assert!(app.redo_stack.is_empty());
}

#[tokio::test]
async fn each_reply_completes_only_the_undo_record_of_its_own_session() {
    let (mut app, _) = app_with_mock_events().await;
    let find = |app: &App, id: &str| {
        app.snapshot
            .events
            .iter()
            .find(|event| event.id == id)
            .unwrap()
            .clone()
    };
    let first = find(&app, "mock-review");
    let second = find(&app, "mock-gym");
    let first_session = move_one_hour_later(&mut app, &first);
    let second_session = move_one_hour_later(&mut app, &second);

    app.apply_update(moved_one_hour_later(first_session, &first));
    app.apply_update(moved_one_hour_later(second_session, &second));
    assert_eq!(app.undo_stack.len(), 2, "each confirmed move is undoable");

    let Some(AppCommand::Event(EventMutation::Update { event: draft, .. })) =
        app.execute_action(UserAction::Undo)
    else {
        panic!("the second move must be reversible");
    };
    assert_eq!(draft.occurrence_id.as_deref(), Some(second.id.as_str()));
    assert_eq!(
        draft.time.as_timed_range(),
        Some((second.start, second.end)),
        "undo must restore the old state of the second event, not of the first"
    );
}

#[tokio::test]
async fn a_move_reply_keeps_an_editor_that_opened_after_the_move() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let session = move_one_hour_later(&mut app, &event);
    app.begin_new_form();
    app.event_form_mut().unwrap().title = "New draft".into();

    app.apply_update(moved_one_hour_later(session, &event));
    assert_eq!(app.mode(), crate::app::Mode::Form);
    assert_eq!(app.event_form().unwrap().title.text(), "New draft");
}

#[tokio::test]
async fn a_save_reply_still_closes_the_editor_that_saved() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    app.begin_edit_event(event.clone());
    let command = app
        .handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
        .expect("an unchanged form still saves");
    let session = dispatch_session(&mut app, command);

    app.apply_update(moved_one_hour_later(session, &event));
    assert_eq!(app.mode(), crate::app::Mode::Normal);
}

#[tokio::test]
async fn a_failed_undo_puts_its_record_back_on_the_undo_stack() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let session = move_one_hour_later(&mut app, &event);
    app.apply_update(moved_one_hour_later(session, &event));
    let record = app.undo_stack.last().cloned().unwrap();

    let undo = app
        .execute_action(UserAction::Undo)
        .expect("a confirmed move must be reversible");
    let session = dispatch_session(&mut app, undo);
    assert!(app.undo_stack.is_empty());
    app.apply_update(WorkerUpdate::MutationFailed {
        session,
        error: "provider rejected the undo".into(),
    });
    assert_eq!(app.undo_stack, vec![record]);
    assert!(app.redo_stack.is_empty());
    assert_eq!(app.mutation_state, MutationState::Failed);
    assert_eq!(status_text(&app), Some("provider rejected the undo"));
}

#[tokio::test]
async fn a_stale_failure_shows_its_error_and_keeps_the_state_of_the_newer_change() {
    let (mut app, _) = app_with_mock_events().await;
    let first_event = snapshot_event(&app, "mock-review");
    let second_event = snapshot_event(&app, "mock-gym");
    // The user drags A, then B, and the helper rejects A.
    let first = move_one_hour_later(&mut app, &first_event);
    let second = move_one_hour_later(&mut app, &second_event);
    app.apply_update(WorkerUpdate::MutationFailed {
        session: first,
        error: "stale failure".into(),
    });
    assert_eq!(app.active_mutation_session, Some(second));
    assert_eq!(app.mutation_state, MutationState::Idle);
    // The event of the older change snaps back, so its error shows.
    assert_eq!(status_text(&app), Some("stale failure"));
    // The pending record of the newer change waits for its own reply.
    assert_eq!(app.pending_history.len(), 1);

    // The success of B does not hide the error of A.
    app.apply_update(moved_one_hour_later(second, &second_event));
    assert_eq!(app.mutation_state, MutationState::Idle);
    assert_eq!(status_text(&app), Some("stale failure"));

    // The next success shows its notice again.
    let third = move_one_hour_later(&mut app, &first_event);
    app.apply_update(moved_one_hour_later(third, &first_event));
    assert_ne!(status_text(&app), Some("stale failure"));
}
