use super::*;
use crate::model::Attendee;
use jiff::{ToSpan as _, civil::date};

#[tokio::test]
async fn undo_history_is_committed_only_after_provider_confirmation() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    app.selected_event = app
        .visible_events()
        .iter()
        .position(|candidate| candidate.id == event.id)
        .unwrap();
    let command = app
        .execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target: EventMoveTarget::Timed {
                start: event.start + SignedDuration::from_hours(1),
                end: event.end + SignedDuration::from_hours(1),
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
                event.start + SignedDuration::from_hours(1),
                event.end + SignedDuration::from_hours(1),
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
    // The move kept the alarms, so the undo keeps them too.
    assert_eq!(alarms, AlarmMutation::Preserve);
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
                event.start + SignedDuration::from_hours(1),
                event.end + SignedDuration::from_hours(1),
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
            event.start + SignedDuration::from_hours(1),
            event.end + SignedDuration::from_hours(1)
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
                event.start + SignedDuration::from_hours(1),
                event.end + SignedDuration::from_hours(1),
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
    let event = snapshot_event_mut(&mut app, "mock-review");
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
    let Some(AppCommand::Event(EventMutation::Update {
        alarms: AlarmMutation::Preserve,
        ..
    })) = app.execute_action(UserAction::Undo)
    else {
        panic!("undo must preserve protected alarms rather than rewrite them");
    };

    let (mut app, _) = app_with_mock_events().await;
    let mut all_day = snapshot_event(&app, "mock-review");
    let all_day_start = date(2026, 9, 10);
    all_day.id = "undo-trusted-all-day".into();
    all_day.calendar_id = "personal".into();
    all_day.all_day = true;
    all_day.all_day_start_date = Some(all_day_start);
    all_day.all_day_end_date_exclusive = Some(all_day_start + 2.days());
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
    let start_date = date(2026, 9, 10);
    all_day.id = "undo-all-day-move".into();
    all_day.calendar_id = "personal".into();
    all_day.all_day = true;
    all_day.all_day_start_date = Some(start_date);
    all_day.all_day_end_date_exclusive = Some(start_date + 2.days());
    all_day.has_recurrence = false;
    all_day.recurrence.clear();
    app.snapshot.events = vec![all_day.clone()];
    let moved = App::reversible_event_draft(&all_day, Some(all_day.id.clone()), false)
        .unwrap()
        .draft;
    let moved_start = start_date + 3.days();
    let moved_end = moved_start + SignedDuration::from_hours(2 * 24);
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
    assert_eq!((undo_start, undo_end), (start_date, start_date + 2.days()));
}

#[tokio::test]
async fn failed_and_recurring_mutations_do_not_create_unsafe_history() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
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
    // After the success, the record gets the identity of the provider. The undo then deletes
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
async fn undo_restores_the_exact_editable_alarm_collection() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event_mut(&mut app, "mock-review");
    event.alarms = vec![Alarm {
        relative_seconds: Some(-15 * 60),
        absolute_date: None,
        is_editable: true,
    }];
    let event = event.clone();
    // The editor removes the alarm, so the undo must write it back.
    let update = EventMutation::Update {
        event: App::reversible_event_draft(&event, Some(event.id.clone()), false)
            .unwrap()
            .draft,
        span: EventSpan::ThisEvent,
        recurrence_scope: None,
        alarms: AlarmMutation::Replace(vec![]),
        time_mutation: EventTimeMutation::ReplaceLegacy,
    };
    let session = dispatch_session(&mut app, update);
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: event.id.clone(),
            before_interval: (event.start, event.end),
            after_interval: (event.start, event.end),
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

#[tokio::test]
async fn a_single_occurrence_change_of_a_series_has_no_record() {
    let (mut app, _) = app_with_mock_events().await;
    let recurring = snapshot_event(&app, "mock-standup");
    let update = EventMutation::Update {
        event: App::reversible_event_draft(&recurring, Some(recurring.id.clone()), false)
            .unwrap()
            .draft,
        span: EventSpan::ThisEvent,
        recurrence_scope: None,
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
            recurrence_scope: None,
        },
    });
    assert!(
        app.undo_stack.is_empty(),
        "an occurrence update of a series"
    );

    let session = dispatch_session(
        &mut app,
        EventMutation::Delete {
            event_id: recurring.id.clone(),
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
        },
    );
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Deleted {
            event_id: recurring.id.clone(),
            interval: (recurring.start, recurring.end),
            recurrence_scope: None,
        },
    });
    assert!(
        app.undo_stack.is_empty(),
        "an occurrence delete of a series"
    );
    assert!(app.pending_history.is_empty());
}

#[tokio::test]
async fn an_update_of_an_event_without_a_valid_interval_has_no_record() {
    let (mut app, _) = app_with_mock_events().await;
    let broken = snapshot_event_mut(&mut app, "mock-review");
    broken.end = broken.start;
    let broken = broken.clone();
    let update = EventMutation::Update {
        event: EventDraft {
            id: Some(broken.id.clone()),
            ..EventDraft::new_fixed(broken.calendar_id.clone(), app.active_date)
        },
        span: EventSpan::ThisEvent,
        recurrence_scope: None,
        alarms: AlarmMutation::Preserve,
        time_mutation: EventTimeMutation::ReplaceLegacy,
    };
    let session = dispatch_session(&mut app, update);
    assert!(
        app.pending_history.is_empty(),
        "the state before has no time"
    );
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: broken.id,
            before_interval: (broken.start, broken.end),
            after_interval: (broken.start, broken.end),
            recurrence_scope: None,
        },
    });
    assert!(app.undo_stack.is_empty());
}

#[tokio::test]
async fn a_delete_of_an_invitation_has_no_record() {
    let (mut app, _) = app_with_mock_events().await;
    let delete = |event: &Event| EventMutation::Delete {
        event_id: event.id.clone(),
        span: EventSpan::ThisEvent,
        recurrence_scope: None,
    };
    let plain = snapshot_event(&app, "mock-review");
    assert!(app.undo_record_for_mutation(&delete(&plain)).is_some());

    let event = snapshot_event_mut(&mut app, "mock-review");
    event.attendees = vec![Attendee::default(); 10];
    let with_attendees = event.clone();
    assert!(
        app.undo_record_for_mutation(&delete(&with_attendees))
            .is_none(),
        "a restore drops the attendees"
    );

    let event = snapshot_event_mut(&mut app, "mock-review");
    event.attendees.clear();
    event.organizer = Some(Attendee::default());
    let with_organizer = event.clone();
    assert!(
        app.undo_record_for_mutation(&delete(&with_organizer))
            .is_none(),
        "a restore drops the organizer"
    );
}

#[tokio::test]
async fn an_update_that_adds_a_repeat_has_no_record() {
    let (app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let mut draft = App::reversible_event_draft(&event, event.provider_id.clone(), false)
        .unwrap()
        .draft;
    draft.recurrence = vec![crate::model::RecurrenceRule {
        frequency: crate::model::RecurrenceFrequency::Weekly,
        interval: 1,
        days_of_week: vec![],
        occurrence_count: None,
        end_date: None,
    }];
    let update = |draft: EventDraft| EventMutation::Update {
        event: draft,
        span: EventSpan::ThisEvent,
        recurrence_scope: None,
        alarms: AlarmMutation::Preserve,
        time_mutation: EventTimeMutation::ReplaceLegacy,
    };
    // The undo would send a `ThisEvent` change without a rule to the new series.
    assert!(
        app.undo_record_for_mutation(&update(draft.clone()))
            .is_none()
    );
    draft.recurrence.clear();
    assert!(app.undo_record_for_mutation(&update(draft)).is_some());
}
