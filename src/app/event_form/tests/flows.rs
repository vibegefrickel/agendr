use super::*;
use crate::test_time::{berlin, zoned};

#[test]
fn dirty_editor_requires_an_explicit_discard_choice() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.enter_modal(Modal::Form(Box::new(EventForm::new(
        0,
        &[CalendarInfo {
            id: "work".into(),
            source_id: "mock-work".into(),
            permissions: CalendarPermissions::default(),
            title: "Work".into(),
            account: String::new(),
            provider: String::new(),
            color: "#fff".into(),
            is_writable: true,
            enabled: true,
            is_default: false,
        }],
        Clock::System.today(),
        9 * 60,
        60,
        &Clock::System,
    ))));
    app.event_form_mut().unwrap().dirty = true;
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::DiscardConfirm);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Form);
    assert!(app.event_form().is_some());
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::DiscardConfirm);
    app.handle_key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Normal);
    assert!(app.event_form().is_none());
}

#[test]
fn mutation_failure_keeps_the_editor_and_its_contents() {
    let mut app = App::new(Config::default(), Snapshot::default());
    let mut form = EventForm::new(
        0,
        &[CalendarInfo {
            id: "work".into(),
            source_id: "mock-work".into(),
            permissions: CalendarPermissions::default(),
            title: "Work".into(),
            account: String::new(),
            provider: String::new(),
            color: "#fff".into(),
            is_writable: true,
            enabled: true,
            is_default: false,
        }],
        Clock::System.today(),
        9 * 60,
        60,
        &Clock::System,
    );
    form.title = "Keep this title".into();
    form.all_day = true;
    form.start = "2026-09-10".into();
    form.end = "2026-09-12".into();
    app.enter_modal(Modal::Form(Box::new(form)));
    let session = dispatch_session(
        &mut app,
        EventMutation::Create {
            event: EventDraft::new_fixed("work".into(), Clock::System.today()),
        },
    );
    app.apply_update(WorkerUpdate::MutationFailed {
        session,
        error: "Unable to save event".into(),
    });
    assert_eq!(app.mutation_state, MutationState::Failed);
    assert_eq!(app.mode(), Mode::Form);
    assert_eq!(app.event_form().unwrap().title.text(), "Keep this title");
    assert_eq!(app.event_form().unwrap().start.text(), "2026-09-10");
    assert_eq!(app.event_form().unwrap().end.text(), "2026-09-12");
}

#[tokio::test]
async fn recurring_edit_scope_requires_a_choice_and_preserves_it_for_retry() {
    let (mut app, backend) = app_with_mock_events().await;
    let stable_id = "mock-standup";
    assert_eq!(app.selected_event_ref().unwrap().id, stable_id);

    app.handle_key(key('e'));
    assert_eq!(app.mode(), Mode::RecurringEditScope);
    assert!(app.event_form().is_none());
    assert_eq!(
        app.recurring_mutation(),
        Some(&RecurringMutation {
            event_id: stable_id.into(),
            action: RecurrenceMutationAction::Edit,
        })
    );
    // Scope modals own their input. Other commands do not reach the app.
    app.handle_key(key('j'));
    app.handle_key(key('x'));
    assert_eq!(app.mode(), Mode::RecurringEditScope);
    assert_eq!(backend.last_update_span(), None);

    app.handle_key(key('1'));
    assert_eq!(app.mode(), Mode::Form);
    assert_eq!(app.event_form().unwrap().span, EventSpan::ThisEvent);
    assert!(app.recurring_mutation().is_none());
    let form = app.event_form_mut().unwrap();
    form.title = format!("{} changed", form.title.text()).into();
    // The weekday token of the mock fixture is opaque. The test covers the scope transport,
    // not the recurrence parser.
    form.recurrence = RecurrenceEditorState::none();
    let command = app
        .handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
        .unwrap();
    // The main loop dispatches the command, so the failure below belongs to its session.
    let WorkerCommand::MutateEvent { session, mutation } = app.dispatch(command) else {
        panic!("an event change gets a session");
    };
    let EventMutation::Update {
        event: draft,
        span: EventSpan::ThisEvent,
        recurrence_scope: Some(RecurrenceMutationScope::ThisEvent),
        alarms: AlarmMutation::Preserve,
        time_mutation: EventTimeMutation::ReplaceLegacy,
    } = *mutation
    else {
        panic!("recurring edit should retain the selected scope");
    };
    backend
        .update_event(
            draft.clone(),
            EventSpan::ThisEvent,
            AlarmMutation::Preserve,
            EventTimeMutation::ReplaceLegacy,
        )
        .await
        .unwrap();
    assert_eq!(backend.last_update_span(), Some(EventSpan::ThisEvent));

    app.apply_update(WorkerUpdate::MutationFailed {
        session,
        error: "opaque failure".into(),
    });
    assert_eq!(app.mode(), Mode::Form);
    assert_eq!(app.event_form().unwrap().span, EventSpan::ThisEvent);
    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)),
        Some(AppCommand::Event(EventMutation::Update {
            span: EventSpan::ThisEvent,
            recurrence_scope: Some(RecurrenceMutationScope::ThisEvent),
            alarms: AlarmMutation::Preserve,
            ..
        }))
    ));

    let (mut future_app, future_backend) = app_with_mock_events().await;
    future_app.handle_key(key('e'));
    future_app.handle_key(key('2'));
    future_app.event_form_mut().unwrap().recurrence = RecurrenceEditorState::none();
    let command = event_mutation(
        future_app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL)),
    );
    let Some(EventMutation::Update {
        event: draft,
        span: EventSpan::FutureEvents,
        recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
        alarms: AlarmMutation::Preserve,
        time_mutation: EventTimeMutation::ReplaceLegacy,
    }) = command
    else {
        panic!("future recurring edit should retain the selected scope");
    };
    future_backend
        .update_event(
            draft,
            EventSpan::FutureEvents,
            AlarmMutation::Preserve,
            EventTimeMutation::ReplaceLegacy,
        )
        .await
        .unwrap();
    assert_eq!(
        future_backend.last_update_span(),
        Some(EventSpan::FutureEvents)
    );
}

#[tokio::test]
async fn recurring_scope_cancellation_and_delete_keep_a_stable_target() {
    let (mut app, backend) = app_with_mock_events().await;
    app.handle_key(key('e'));
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Normal);
    assert!(app.event_form().is_none());
    assert!(app.recurring_mutation().is_none());

    app.handle_key(key('x'));
    assert_eq!(app.mode(), Mode::RecurringDeleteScope);
    app.handle_key(key('2'));
    assert_eq!(app.mode(), Mode::Delete);
    assert_eq!(app.delete_flow().unwrap().span(), EventSpan::FutureEvents);
    assert_eq!(app.delete_flow().unwrap().event_id, "mock-standup");
    // A cancel of the confirmation clears the stable target and the scope.
    app.handle_key(key('n'));
    assert_eq!(app.mode(), Mode::Normal);
    assert!(app.delete_flow().is_none());
    assert_eq!(backend.last_delete_span(), None);

    app.handle_key(key('x'));
    app.handle_key(key('1'));
    // A selection change while a modal is open must not change the delete target.
    app.selected_event = 1;
    let command = event_mutation(app.handle_key(key('y')));
    let Some(EventMutation::Delete {
        event_id: id,
        span: EventSpan::ThisEvent,
        recurrence_scope: Some(RecurrenceMutationScope::ThisEvent),
    }) = command
    else {
        panic!("confirmation should retain the recurring event ID and scope");
    };
    assert_eq!(id, "mock-standup");
    let now = app.clock.zoned_now().timestamp();
    let event = backend
        .events(
            now - SignedDuration::from_hours(7 * 24),
            now + SignedDuration::from_hours(7 * 24),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == id)
        .unwrap();
    backend
        .delete_event(
            EventMutationTarget {
                provider_id: event.provider_id.unwrap(),
                calendar_id: event.calendar_id,
                occurrence_start: event.start,
            },
            EventSpan::ThisEvent,
        )
        .await
        .unwrap();
    assert_eq!(backend.last_delete_span(), Some(EventSpan::ThisEvent));
}

#[tokio::test]
async fn recurring_scope_handles_disappearing_and_read_only_events_safely() {
    let (mut app, _backend) = app_with_mock_events().await;
    app.handle_key(key('e'));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: app
            .snapshot
            .events
            .iter()
            .filter(|event| event.id != "mock-standup")
            .cloned()
            .collect(),
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(app.clock.zoned_now().timestamp()),
    }));
    assert!(app.handle_key(key('1')).is_none());
    assert_eq!(app.mode(), Mode::Normal);
    assert!(app.recurring_mutation().is_none());
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Event no longer exists")
    );

    let (mut app, backend) = app_with_mock_events().await;
    let mut readonly = app.snapshot.events[0].clone();
    readonly.calendar_id = "holidays".into();
    app.snapshot.events = vec![readonly];
    app.selected_event = 0;
    // A read-only series opens the read-only editor and asks no scope question.
    app.handle_key(key('e'));
    assert_eq!(app.mode(), Mode::View);
    assert!(app.event_form().is_some_and(EventForm::is_read_only));
    assert!(app.recurring_mutation().is_none());
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Normal);
    app.handle_key(key('x'));
    assert_eq!(app.mode(), Mode::Normal);
    assert!(app.recurring_mutation().is_none());
    assert_eq!(backend.last_update_span(), None);
    assert_eq!(backend.last_delete_span(), None);
}

#[tokio::test]
async fn non_recurring_edits_bypass_scope_and_recurring_future_scope_does_not_leak() {
    let (mut app, _) = app_with_mock_events().await;
    app.handle_key(key('e'));
    app.handle_key(key('2'));
    assert_eq!(app.event_form().unwrap().span, EventSpan::FutureEvents);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Normal);

    app.selected_event = app
        .visible_events()
        .iter()
        .position(|event| !event.has_recurrence)
        .unwrap();
    app.handle_key(key('e'));
    assert_eq!(app.mode(), Mode::Form);
    assert_eq!(app.event_form().unwrap().span, EventSpan::ThisEvent);
    assert!(app.recurring_mutation().is_none());
}

#[tokio::test]
async fn navigation_keys_leave_the_locked_alerts_field_of_an_all_day_form() {
    let (mut app, backend) = app_with_mock_events().await;
    let event = september_event(&backend, "mock-all-day-one").await;
    app.begin_edit_event(event);
    assert!(
        !app.event_form()
            .unwrap()
            .alarm_state
            .allows_all_day_actions()
    );
    select_form_field(&mut app, FormField::Alarms);

    app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_ne!(app.event_form().unwrap().field(), FormField::Alarms);
    app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE));
    assert_eq!(app.event_form().unwrap().field(), FormField::Alarms);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn a_second_save_during_a_save_sends_nothing() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    open_form_mut(&mut app).title = "Planning".into();
    app.mutation_state = MutationState::Saving;
    let command = app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    assert!(command.is_none());
    assert_eq!(app.mutation_state, MutationState::Saving);
    assert!(app.status().is_none());
}

#[tokio::test]
async fn a_save_with_an_invalid_draft_shows_the_error_and_keeps_the_form() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    let command = app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    assert!(command.is_none());
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Title is required")
    );
    assert_eq!(app.mutation_state, MutationState::Idle);
    assert_eq!(app.mode(), Mode::Form);
}

#[tokio::test]
async fn a_save_with_invalid_all_day_dates_shows_the_time_error() {
    let (mut app, backend) = app_with_mock_events().await;
    let event = september_event(&backend, "mock-all-day-multi").await;
    app.begin_edit_event(event);
    open_form_mut(&mut app).end = "not a date".into();
    let command = app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    assert!(command.is_none());
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("All-day end date must use YYYY-MM-DD")
    );
    assert_eq!(app.mutation_state, MutationState::Idle);
}

#[tokio::test]
async fn answering_yes_to_the_discard_question_saves_the_form() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    for character in "Planning".chars() {
        app.handle_key(key(character));
    }
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.mode(), Mode::DiscardConfirm);

    let command = app.handle_key(key('y'));
    let Some(EventMutation::Create { event }) = event_mutation(command) else {
        panic!("yes must save the new event as a create");
    };
    assert_eq!(event.title, "Planning");
    assert_eq!(app.mutation_state, MutationState::Saving);
    assert_eq!(app.mode(), Mode::Form);
}

#[tokio::test]
async fn other_keys_keep_the_discard_question_open() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    open_form_mut(&mut app).dirty = true;
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.mode(), Mode::DiscardConfirm);

    assert!(app.handle_key(key('x')).is_none());
    assert_eq!(app.mode(), Mode::DiscardConfirm);
    assert!(app.event_form().is_some());
}

#[test]
fn a_new_form_needs_a_writable_calendar() {
    let mut app = App::with_clock(
        Config::default(),
        Snapshot::default(),
        Clock::Fixed(zoned(&berlin(), date(2026, 9, 10).at(10, 0, 0, 0))),
    );
    app.begin_new_form();
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("No writable calendars are available")
    );
}

#[tokio::test]
async fn a_duplicate_is_refused_for_a_read_only_calendar() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    for calendar in &mut app.snapshot.calendars {
        if calendar.id == event.calendar_id {
            calendar.is_writable = false;
        }
    }
    app.begin_duplicate_event(&event);
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("This calendar is read-only")
    );
}

#[tokio::test]
async fn a_duplicate_is_refused_for_protected_alarms() {
    let (mut app, _) = app_with_mock_events().await;
    let mut event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    event.alarms = vec![Alarm {
        relative_seconds: Some(-300),
        absolute_date: None,
        is_editable: false,
    }];
    app.begin_duplicate_event(&event);
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("This event has custom/protected alarms and cannot be duplicated")
    );
}

#[tokio::test]
async fn a_duplicate_is_refused_for_an_all_day_event_with_a_relative_alarm() {
    let (mut app, _) = app_with_mock_events().await;
    let mut event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    event.all_day = true;
    event.alarms = vec![Alarm {
        relative_seconds: Some(-300),
        absolute_date: None,
        is_editable: true,
    }];
    app.begin_duplicate_event(&event);
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("This event has custom/protected alarms and cannot be duplicated")
    );
}

#[tokio::test]
async fn the_delete_question_refuses_an_event_that_vanished_and_ignores_other_keys() {
    let (mut app, _) = app_with_mock_events().await;
    let review = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    app.snapshot.events = vec![review];
    app.selected_event = 0;
    app.handle_key(key('x'));
    assert_eq!(app.mode(), Mode::Delete);

    assert!(app.handle_key(key('x')).is_none());
    assert_eq!(app.mode(), Mode::Delete);

    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(app.clock.zoned_now().timestamp()),
    }));
    assert!(app.handle_key(key('y')).is_none());
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Event no longer exists")
    );
}

#[tokio::test]
async fn the_delete_and_the_scope_answers_do_nothing_without_their_question() {
    let (mut app, _) = app_with_mock_events().await;
    let events = app.snapshot.events.clone();
    assert!(app.handle_delete(key('y')).is_none());
    assert!(app.handle_recurring_scope(key('1')).is_none());
    assert_eq!(app.mode(), Mode::Normal);
    assert!(app.status().is_none());
    assert_eq!(app.snapshot.events, events);
}
