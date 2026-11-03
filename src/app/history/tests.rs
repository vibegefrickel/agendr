use super::*;
use crate::{
    app::{
        AppCommand, Modal, QueryList, WorkerCommand,
        action::UserAction,
        drag::EventMoveTarget,
        palette::PaletteCommand,
        test_support::{app_with_mock_events, dispatch_session, key},
        worker::WorkerUpdate,
    },
    model::{Alarm, RecurrenceMutationScope},
};
use chrono::{Duration, NaiveDate};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[tokio::test]
async fn undo_history_is_committed_only_after_provider_confirmation() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    app.selected_event = app
        .visible_events()
        .iter()
        .position(|candidate| candidate.id == event.id)
        .unwrap();
    let command = app
        .execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target: EventMoveTarget::Timed {
                start: event.start + Duration::hours(1),
                end: event.end + Duration::hours(1),
            },
        })
        .expect("a movable event must produce an update");
    let session = dispatch_session(&mut app, command);
    assert!(
        app.undo_stack.is_empty(),
        "unconfirmed work is not undoable"
    );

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
    assert_eq!(app.undo_stack.len(), 1);
    assert!(app.redo_stack.is_empty());
    app.apply_update(WorkerUpdate::Snapshot(app.snapshot.clone()));
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some(event.id.as_str())
    );
    assert_eq!(
        app.undo_stack.len(),
        1,
        "authoritative refresh retains confirmed history"
    );

    let Some(AppCommand::Event(EventMutation::Update {
        event: draft,
        span,
        recurrence_scope: scope,
        alarms,
        time_mutation: mutation,
    })) = app.execute_action(UserAction::Undo)
    else {
        panic!("confirmed move must be reversible");
    };
    assert_eq!(draft.time.as_timed_range(), Some((event.start, event.end)));
    assert_eq!(span, EventSpan::ThisEvent);
    assert_eq!(scope, None);
    assert_eq!(alarms, AlarmMutation::Replace(event.alarms.clone()));
    assert_eq!(mutation, EventTimeMutation::ReplaceLegacy);

    let session = dispatch_session(
        &mut app,
        EventMutation::Update {
            event: draft,
            span,
            recurrence_scope: scope,
            alarms,
            time_mutation: mutation,
        },
    );
    app.apply_update(WorkerUpdate::MutationSucceeded {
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
    assert!(app.undo_stack.is_empty());
    assert_eq!(app.redo_stack.len(), 1);

    let Some(AppCommand::Event(EventMutation::Update { event: draft, .. })) =
        app.execute_action(UserAction::Redo)
    else {
        panic!("confirmed undo must be redoable");
    };
    assert_eq!(
        draft.time.as_timed_range(),
        Some((
            event.start + Duration::hours(1),
            event.end + Duration::hours(1)
        ))
    );
    let session = dispatch_session(
        &mut app,
        EventMutation::Update {
            event: draft,
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            alarms: AlarmMutation::Replace(event.alarms.clone()),
            time_mutation: EventTimeMutation::ReplaceLegacy,
        },
    );
    app.apply_update(WorkerUpdate::MutationSucceeded {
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
    assert_eq!(app.undo_stack.len(), 1);
    assert!(app.redo_stack.is_empty());
}

#[tokio::test]
async fn undo_history_preserves_all_day_dates_and_protected_alarms() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter_mut()
        .find(|event| event.id == "mock-review")
        .unwrap();
    event.alarms = vec![Alarm {
        relative_seconds: None,
        absolute_date: Some(event.start),
        is_editable: false,
    }];
    let event = event.clone();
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
    let Some(AppCommand::Event(EventMutation::Update {
        alarms: AlarmMutation::Preserve,
        ..
    })) = app.execute_action(UserAction::Undo)
    else {
        panic!("undo must preserve protected alarms rather than rewrite them");
    };

    let (mut app, _) = app_with_mock_events().await;
    let mut all_day = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let all_day_start = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    all_day.id = "undo-trusted-all-day".into();
    all_day.calendar_id = "personal".into();
    all_day.all_day = true;
    all_day.all_day_start_date = Some(all_day_start);
    all_day.all_day_end_date_exclusive = Some(all_day_start + Duration::days(2));
    app.snapshot.events.push(all_day.clone());
    let delete = EventMutation::Delete {
        event_id: all_day.id.clone(),
        span: EventSpan::ThisEvent,
        recurrence_scope: None,
    };
    let session = dispatch_session(&mut app, delete);
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Deleted {
            event_id: all_day.id.clone(),
            interval: (all_day.start, all_day.end),
            recurrence_scope: None,
        },
    });
    let Some(AppCommand::Event(EventMutation::Create { event: draft })) =
        app.execute_action(UserAction::Undo)
    else {
        panic!("a confirmed non-recurring deletion must be restorable");
    };
    assert_eq!(
        draft.time.as_all_day_range(),
        all_day.all_day_date_range(),
        "undo must restore floating all-day dates, never compatibility instants"
    );

    let (mut app, _) = app_with_mock_events().await;
    let mut all_day = app.snapshot.events[0].clone();
    let start_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    all_day.id = "undo-all-day-move".into();
    all_day.calendar_id = "personal".into();
    all_day.all_day = true;
    all_day.all_day_start_date = Some(start_date);
    all_day.all_day_end_date_exclusive = Some(start_date + Duration::days(2));
    all_day.has_recurrence = false;
    all_day.recurrence.clear();
    app.snapshot.events = vec![all_day.clone()];
    let moved = App::reversible_event_draft(&all_day, Some(all_day.id.clone()), false)
        .unwrap()
        .draft;
    let moved_start = start_date + Duration::days(3);
    let moved_end = moved_start + Duration::days(2);
    let move_command = EventMutation::Update {
        event: moved,
        span: EventSpan::ThisEvent,
        recurrence_scope: None,
        alarms: AlarmMutation::Preserve,
        time_mutation: EventTimeMutation::ReplaceAllDay {
            start_date: moved_start,
            end_date_exclusive: moved_end,
        },
    };
    let session = dispatch_session(&mut app, move_command);
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: all_day.id.clone(),
            before_interval: (all_day.start, all_day.end),
            after_interval: (all_day.start, all_day.end),
            recurrence_scope: None,
        },
    });
    assert_eq!(app.undo_stack.len(), 1);
    let Some(AppCommand::Event(EventMutation::Update {
        event: undo_draft,
        time_mutation:
            EventTimeMutation::ReplaceAllDay {
                start_date: undo_start,
                end_date_exclusive: undo_end,
            },
        ..
    })) = app.execute_action(UserAction::Undo)
    else {
        panic!("trusted all-day update must be reversible");
    };
    assert!(matches!(
        undo_draft.time,
        EventTimeInput::LegacyAllDayUnknown { .. }
    ));
    assert_eq!(
        (undo_start, undo_end),
        (start_date, start_date + Duration::days(2))
    );
}

#[tokio::test]
async fn failed_and_recurring_mutations_do_not_create_unsafe_history() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let draft = App::reversible_event_draft(&event, None, true)
        .unwrap()
        .draft;
    let create = EventMutation::Create { event: draft };
    let session = dispatch_session(&mut app, create.clone());
    app.apply_update(WorkerUpdate::MutationFailed {
        session,
        error: "provider rejected create".into(),
    });
    assert!(app.undo_stack.is_empty());
    assert!(app.redo_stack.is_empty());

    let session = dispatch_session(&mut app, create.clone());
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Created {
            event_id: "provider-created".into(),
            interval: (event.start, event.end),
        },
    });
    let mut snapshot = app.snapshot.clone();
    let mut created = event.clone();
    created.id = "provider-created".into();
    created.has_recurrence = false;
    created.recurrence.clear();
    snapshot.events.push(created);
    app.apply_update(WorkerUpdate::Snapshot(snapshot));
    assert_eq!(app.undo_stack.len(), 1);
    // The record gets the identity of the provider after the success, so that the undo deletes
    // that exact event and does not guess from its title.
    let Some(AppCommand::Event(EventMutation::Delete {
        event_id: id,
        span: EventSpan::ThisEvent,
        recurrence_scope: None,
    })) = app.execute_action(UserAction::Undo)
    else {
        panic!("a confirmed non-recurring create must be reversible");
    };
    assert_eq!(id, "provider-created");
    let session = dispatch_session(
        &mut app,
        EventMutation::Delete {
            event_id: id.clone(),
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
        },
    );
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Deleted {
            event_id: id,
            interval: (event.start, event.end),
            recurrence_scope: None,
        },
    });
    assert!(matches!(
        app.execute_action(UserAction::Redo),
        Some(AppCommand::Event(EventMutation::Create { .. }))
    ));

    let (mut app, _) = app_with_mock_events().await;
    let recurring = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-standup")
        .unwrap()
        .clone();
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
            event_id: recurring.id.clone(),
            before_interval: (recurring.start, recurring.end),
            after_interval: (recurring.start, recurring.end),
            recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
        },
    });
    assert!(
        app.undo_stack.is_empty(),
        "series/split scope is intentionally not reversible yet"
    );
}

#[tokio::test]
async fn undo_history_is_bounded() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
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
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let first = app
        .execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target: EventMoveTarget::Timed {
                start: event.start + Duration::hours(1),
                end: event.end + Duration::hours(1),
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
                event.start + Duration::hours(1),
                event.end + Duration::hours(1),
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
                event.start + Duration::hours(1),
                event.end + Duration::hours(1),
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
                start: event.start + Duration::hours(2),
                end: event.end + Duration::hours(2),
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
                event.start + Duration::hours(2),
                event.end + Duration::hours(2),
            ),
            recurrence_scope: None,
        },
    });
    assert_eq!(app.undo_stack.len(), 1);
    assert!(app.redo_stack.is_empty());
}

#[tokio::test]
async fn stale_or_read_only_history_is_retained_without_dispatching_an_inverse() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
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
        app.status().map(|status| status.text.as_str()),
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
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("This calendar is read-only")
    );
}

#[tokio::test]
async fn undo_shortcut_and_palette_dispatch_the_existing_history_actions() {
    let (mut keyboard, _) = app_with_mock_events().await;
    let event = keyboard
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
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
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Nothing to undo")
    );
    app.enter_modal(Modal::Palette(QueryList {
        query: "undo".into(),
        selected: 0,
    }));
    app.handle_palette(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Nothing to undo")
    );

    let recurring = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-standup")
        .unwrap()
        .clone();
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
async fn undo_restores_the_exact_editable_alarm_collection() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter_mut()
        .find(|event| event.id == "mock-review")
        .unwrap();
    event.alarms = vec![Alarm {
        relative_seconds: Some(-15 * 60),
        absolute_date: None,
        is_editable: true,
    }];
    let event = event.clone();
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
            event_id: event.id,
            before_interval: (event.start, event.end),
            after_interval: (
                event.start + Duration::hours(1),
                event.end + Duration::hours(1),
            ),
            recurrence_scope: None,
        },
    });
    let Some(AppCommand::Event(EventMutation::Update {
        alarms: AlarmMutation::Replace(alarms),
        ..
    })) = app.execute_action(UserAction::Undo)
    else {
        panic!("editable alarm state must be restored exactly");
    };
    assert_eq!(alarms, event.alarms);
}

/// Moves `event` one hour later through the key path and gives the session of the move.
fn move_one_hour_later(app: &mut App, event: &Event) -> u64 {
    let command = app
        .execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target: EventMoveTarget::Timed {
                start: event.start + Duration::hours(1),
                end: event.end + Duration::hours(1),
            },
        })
        .expect("a movable event must produce an update");
    dispatch_session(app, command)
}

/// Gives the provider reply of a one-hour move of `event`.
fn moved_one_hour_later(session: u64, event: &Event) -> WorkerUpdate {
    WorkerUpdate::MutationSucceeded {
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
    }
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
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let session = move_one_hour_later(&mut app, &event);
    app.begin_new_form();
    app.event_form_mut().unwrap().title = "New draft".into();

    app.apply_update(moved_one_hour_later(session, &event));
    assert_eq!(app.mode(), crate::app::Mode::Form);
    assert_eq!(app.event_form().unwrap().title, "New draft");
}

#[tokio::test]
async fn a_save_reply_still_closes_the_editor_that_saved() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    app.begin_edit_event(event.clone());
    let command = app
        .handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
        .expect("an unchanged form still saves");
    let session = dispatch_session(&mut app, command);

    app.apply_update(moved_one_hour_later(session, &event));
    assert_eq!(app.mode(), crate::app::Mode::Normal);
}

#[tokio::test]
async fn undo_of_an_event_without_provider_identity_explains_and_keeps_the_record() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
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
        app.status().map(|status| status.text.as_str()),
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
