use super::*;

#[tokio::test]
async fn stale_or_read_only_history_is_retained_without_dispatching_an_inverse() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let command = app
        .execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target: EventMoveTarget::Timed {
                start: event.start + Duration::hours(1),
                end: event.end + Duration::hours(1),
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
                event.start + Duration::hours(1),
                event.end + Duration::hours(1),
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
                start: event.start + Duration::hours(1),
                end: event.end + Duration::hours(1),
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
                event.start + Duration::hours(1),
                event.end + Duration::hours(1),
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
                event.start + Duration::hours(1),
                event.end + Duration::hours(1),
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
                start: event.start + Duration::hours(1),
                end: event.end + Duration::hours(1),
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
                event.start + Duration::hours(1),
                event.end + Duration::hours(1),
            ),
            recurrence_scope: None,
        },
    });
    let undo_entry = palette
        .palette_entries()
        .into_iter()
        .find(|entry| entry.command == PaletteCommand::Undo)
        .unwrap();
    assert!(undo_entry.enabled);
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
    assert!(!undo_entry.enabled);
    assert_eq!(undo_entry.unavailable_reason(), "Nothing to undo");
    assert!(!redo_entry.enabled);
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
    assert!(!undo_entry.enabled, "recurring changes must stay excluded");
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
