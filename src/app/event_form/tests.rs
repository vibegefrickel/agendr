use super::{draft::parse_local, *};
use crate::{
    app::{
        App, AppCommand, ClockZone, Modal, Mode,
        history::MutationState,
        test_support::{app_with_mock_events, dispatch_session, event_mutation, key},
        worker::{EventMutation, WorkerCommand, WorkerUpdate},
    },
    backend::CalendarBackend,
    config::Config,
    model::{
        Alarm, AlarmMutation, AuthorizationStatus, CalendarPermissions, EventMutationTarget,
        EventTimeInput, EventTimeMutation, Snapshot,
    },
};
use chrono::TimeZone;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[tokio::test]
async fn duplicate_copies_lossless_relative_and_absolute_alarms_into_create_payload() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut event = backend
        .events(
            Utc::now() - Duration::days(1),
            Utc::now() + Duration::days(1),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == "mock-standup")
        .unwrap();
    let instant = Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap();
    event.alarms.push(Alarm {
        relative_seconds: None,
        absolute_date: Some(instant),
        is_editable: true,
    });
    let form = EventForm::duplicate_from(&event, &calendars, Clock::System);
    let (draft, _, mutation) = form.to_draft(&calendars, Clock::System).unwrap();
    assert!(draft.id.is_none());
    assert_eq!(draft.alarms, event.alarms);
    assert_eq!(mutation, AlarmMutation::Replace(event.alarms));
}

#[tokio::test]
async fn trusted_all_day_duplicate_uses_the_original_date_range() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let event = backend
        .events(
            "2026-09-01T00:00:00Z".parse().unwrap(),
            "2026-10-01T00:00:00Z".parse().unwrap(),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == "mock-all-day-multi")
        .unwrap();
    let form = EventForm::duplicate_from(&event, &calendars, Clock::System);
    let (draft, _, _) = form.to_draft(&calendars, Clock::System).unwrap();
    assert_eq!(
        draft.time,
        EventTimeInput::AllDay {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
        }
    );
    let _created = backend.create_event(draft).await.unwrap();
    assert_eq!(
        backend.last_created_time(),
        Some(EventTimeInput::AllDay {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
        })
    );
}

#[tokio::test]
async fn legacy_all_day_duplicate_is_rejected_without_a_create_request() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let event = backend
        .events(
            "2026-09-01T00:00:00Z".parse().unwrap(),
            "2026-10-01T00:00:00Z".parse().unwrap(),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == "mock-all-day-legacy")
        .unwrap();
    let form = EventForm::duplicate_from(&event, &calendars, Clock::System);
    assert!(
        form.to_draft(&calendars, Clock::System)
            .unwrap_err()
            .contains("Cannot safely duplicate legacy all-day")
    );
    assert_eq!(backend.last_created_time(), None);
}

#[tokio::test]
async fn all_day_duplicate_preserves_dates_across_dst_without_elapsed_time_math() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut event = backend
        .events(
            "2026-09-01T00:00:00Z".parse().unwrap(),
            "2026-10-01T00:00:00Z".parse().unwrap(),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == "mock-all-day-multi")
        .unwrap();
    event.all_day_start_date = Some(NaiveDate::from_ymd_opt(2026, 3, 28).unwrap());
    event.all_day_end_date_exclusive = Some(NaiveDate::from_ymd_opt(2026, 3, 31).unwrap());
    let form = EventForm::duplicate_from(&event, &calendars, Clock::System);
    let (draft, _, _) = form.to_draft(&calendars, Clock::System).unwrap();
    assert_eq!(
        draft.time.as_all_day_range(),
        Some((
            NaiveDate::from_ymd_opt(2026, 3, 28).unwrap(),
            NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
        ))
    );
}

#[tokio::test]
async fn event_form_create_all_day_uses_floating_dates_and_preserves_fields() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut form = EventForm::new(
        0,
        &calendars,
        NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        9 * 60,
        60,
        Clock::System,
    );
    form.title = "Conference".into();
    form.location = "Berlin".into();
    form.notes = "Bring badge".into();
    form.all_day = true;
    form.start = "2026-09-10".into();
    form.end = "2026-09-12".into();
    let (draft, _, _) = form.to_draft(&calendars, Clock::System).unwrap();
    assert_eq!(
        draft.time,
        EventTimeInput::AllDay {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
        }
    );
    assert_eq!(draft.location, "Berlin");
    assert_eq!(draft.notes, "Bring badge");
    let created = backend.create_event(draft).await.unwrap();
    assert_eq!(
        created.all_day_date_range(),
        Some((
            NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
        ))
    );
}

#[tokio::test]
async fn event_form_create_all_day_keeps_single_day_and_dst_crossing_dates() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    for (start, end, exclusive) in [
        ("2026-09-10", "2026-09-10", "2026-09-11"),
        ("2026-03-28", "2026-03-30", "2026-03-31"),
    ] {
        let mut form = EventForm::new(
            0,
            &calendars,
            NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            9 * 60,
            60,
            Clock::System,
        );
        form.title = "All-day".into();
        form.all_day = true;
        form.start = start.into();
        form.end = end.into();
        let (draft, _, _) = form.to_draft(&calendars, Clock::System).unwrap();
        assert_eq!(
            draft.time.as_all_day_range(),
            Some((
                NaiveDate::parse_from_str(start, "%Y-%m-%d").unwrap(),
                NaiveDate::parse_from_str(exclusive, "%Y-%m-%d").unwrap(),
            ))
        );
    }
}

#[tokio::test]
async fn event_form_create_all_day_rejects_reversed_dates_without_backend_mutation() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut form = EventForm::new(
        0,
        &calendars,
        NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        9 * 60,
        60,
        Clock::System,
    );
    form.title = "Invalid all-day".into();
    form.all_day = true;
    form.start = "2026-09-12".into();
    form.end = "2026-09-10".into();
    assert!(form.to_draft(&calendars, Clock::System).is_err());
    assert_eq!(backend.last_created_time(), None);
}

#[tokio::test]
async fn event_form_timed_create_retains_instant_input_behavior() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut form = EventForm::new(
        0,
        &calendars,
        NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        9 * 60,
        60,
        Clock::System,
    );
    form.title = "Timed".into();
    form.start = "2026-09-10 09:00".into();
    form.end = "2026-09-10 10:00".into();
    let (draft, _, _) = form.to_draft(&calendars, Clock::System).unwrap();
    assert_eq!(
        draft.time.as_timed_range(),
        Some((
            parse_local("2026-09-10 09:00", ClockZone::Machine).unwrap(),
            parse_local("2026-09-10 10:00", ClockZone::Machine).unwrap(),
        ))
    );
}

#[tokio::test]
async fn unified_editor_tracks_create_edit_and_duplicate_origins() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let event = backend
        .events(
            Utc::now() - Duration::days(1),
            Utc::now() + Duration::days(1),
            &[],
        )
        .await
        .unwrap()
        .remove(0);

    let create = EventForm::new(
        0,
        &calendars,
        Clock::System.today(),
        9 * 60,
        60,
        Clock::System,
    );
    assert_eq!(create.editor_mode, EditorMode::Create);
    let edit = EventForm::from_event(&event, &calendars, Clock::System);
    assert_eq!(
        edit.editor_mode,
        EditorMode::Edit {
            event_id: event.id.clone()
        }
    );
    let duplicate = EventForm::duplicate_from(&event, &calendars, Clock::System);
    assert_eq!(
        duplicate.editor_mode,
        EditorMode::Duplicate {
            source_id: event.id
        }
    );
    assert_eq!(duplicate.id, None);
    assert_eq!(duplicate.recurrence, RecurrenceEditorState::None);
}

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
        }],
        Clock::System.today(),
        9 * 60,
        60,
        Clock::System,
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
        }],
        Clock::System.today(),
        9 * 60,
        60,
        Clock::System,
    );
    form.title = "Keep this title".into();
    form.all_day = true;
    form.start = "2026-09-10".into();
    form.end = "2026-09-12".into();
    app.enter_modal(Modal::Form(Box::new(form)));
    let session = dispatch_session(
        &mut app,
        EventMutation::Create {
            event: EventDraft::new("work".into(), Clock::System.today()),
        },
    );
    app.apply_update(WorkerUpdate::MutationFailed {
        session,
        error: "Unable to save event".into(),
    });
    assert_eq!(app.mutation_state, MutationState::Failed);
    assert_eq!(app.mode(), Mode::Form);
    assert_eq!(app.event_form().unwrap().title, "Keep this title");
    assert_eq!(app.event_form().unwrap().start, "2026-09-10");
    assert_eq!(app.event_form().unwrap().end, "2026-09-12");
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
    app.handle_key(key('d'));
    assert_eq!(app.mode(), Mode::RecurringEditScope);
    assert_eq!(backend.last_update_span(), None);

    app.handle_key(key('1'));
    assert_eq!(app.mode(), Mode::Form);
    assert_eq!(app.event_form().unwrap().span, EventSpan::ThisEvent);
    assert!(app.recurring_mutation().is_none());
    let form = app.event_form_mut().unwrap();
    form.title.push_str(" changed");
    // The weekday token of the mock fixture is opaque. The test checks the scope transport,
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

    app.handle_key(key('d'));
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

    app.handle_key(key('d'));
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
    let event = backend
        .events(
            Utc::now() - Duration::days(7),
            Utc::now() + Duration::days(7),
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
        updated_at: Some(Utc::now()),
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
    app.handle_key(key('e'));
    assert_eq!(app.mode(), Mode::Normal);
    app.handle_key(key('d'));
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

/// Loads one of the September fixtures of the mock backend, which `app_with_mock_events` skips.
async fn september_event(backend: &crate::backend::MockBackend, id: &str) -> Event {
    backend
        .events(
            "2026-09-01T00:00:00Z".parse().unwrap(),
            "2026-10-01T00:00:00Z".parse().unwrap(),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == id)
        .unwrap()
}

/// Selects `field` in the open event form.
fn select_form_field(app: &mut App, field: FormField) {
    let form = app.event_form_mut().unwrap();
    form.selected = form
        .visible_fields()
        .iter()
        .position(|candidate| *candidate == field)
        .unwrap();
}

/// Presses Ctrl-S and gives the update that the form sends.
fn saved_update(app: &mut App) -> (EventDraft, AlarmMutation, EventTimeMutation) {
    let command = app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    let Some(EventMutation::Update {
        event,
        alarms,
        time_mutation,
        ..
    }) = event_mutation(command)
    else {
        panic!("an existing event must save as an update");
    };
    (event, alarms, time_mutation)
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
async fn a_timed_event_switched_to_all_day_saves_its_all_day_dates() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let date = event.start.with_timezone(&app.clock.zone()).date_naive();
    app.begin_edit_event(event);
    let timed_start = app.event_form().unwrap().start.clone();
    select_form_field(&mut app, FormField::AllDay);
    app.handle_key(key(' '));
    assert!(app.event_form().unwrap().all_day);
    assert_eq!(app.event_form().unwrap().start, date.to_string());

    // A switch back gives the timed text of the user again.
    app.handle_key(key(' '));
    assert_eq!(app.event_form().unwrap().start, timed_start);
    app.handle_key(key(' '));

    // The user types a date-only end, as every all-day form shows it.
    let end = date + Duration::days(1);
    app.event_form_mut().unwrap().end = end.to_string();
    let (draft, _, time_mutation) = saved_update(&mut app);
    assert_eq!(
        time_mutation,
        EventTimeMutation::ReplaceAllDay {
            start_date: date,
            end_date_exclusive: end + Duration::days(1),
        }
    );
    assert!(matches!(
        draft.time,
        EventTimeInput::LegacyAllDayUnknown { .. }
    ));
}

#[tokio::test]
async fn an_all_day_event_switched_to_timed_saves_a_timed_range() {
    let (mut app, backend) = app_with_mock_events().await;
    let event = september_event(&backend, "mock-all-day-one").await;
    app.begin_edit_event(event);
    select_form_field(&mut app, FormField::AllDay);
    app.handle_key(key(' '));
    assert!(!app.event_form().unwrap().all_day);

    let (draft, _, time_mutation) = saved_update(&mut app);
    assert_eq!(time_mutation, EventTimeMutation::ReplaceLegacy);
    let (start, end) = draft
        .time
        .as_timed_range()
        .expect("a timed save must send a timed range");
    let zone = app.clock.zone();
    assert_eq!(
        start.with_timezone(&zone).naive_local(),
        NaiveDate::from_ymd_opt(2026, 9, 10)
            .unwrap()
            .and_hms_opt(9, 0, 0)
            .unwrap()
    );
    assert!(end > start);
}

#[tokio::test]
async fn the_all_day_toggle_keeps_the_alarm_edits_of_the_user() {
    let (mut app, _) = app_with_mock_events().await;
    let mut event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    event.alarms = vec![Alarm {
        relative_seconds: None,
        absolute_date: Some(event.start - Duration::hours(1)),
        is_editable: true,
    }];
    app.begin_edit_event(event);
    select_form_field(&mut app, FormField::Alarms);
    app.handle_key(key('d'));
    let edited = app.event_form().unwrap().alarm_state.clone();
    select_form_field(&mut app, FormField::AllDay);

    app.handle_key(key(' '));
    assert_eq!(app.event_form().unwrap().alarm_state, edited);
    app.handle_key(key(' '));
    assert_eq!(app.event_form().unwrap().alarm_state, edited);
    app.handle_key(key(' '));
    let (_, alarms, _) = saved_update(&mut app);
    assert_eq!(alarms, AlarmMutation::Replace(vec![]));
}

/// Loads the mock stand-up, the event that the follow-up tests below edit.
async fn mock_standup() -> (Vec<CalendarInfo>, Event) {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let event = backend
        .events(
            Utc::now() - Duration::days(1),
            Utc::now() + Duration::days(1),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == "mock-standup")
        .unwrap();
    (calendars, event)
}

#[tokio::test]
async fn an_untitled_event_saves_without_a_title_but_a_new_event_needs_one() {
    let (calendars, mut event) = mock_standup().await;
    event.title = String::new();
    let edit = EventForm::from_event(&event, &calendars, Clock::System);
    let (draft, _, _) = edit.to_draft(&calendars, Clock::System).unwrap();
    assert_eq!(draft.title, "");

    let duplicate = EventForm::duplicate_from(&event, &calendars, Clock::System);
    assert_eq!(
        duplicate.to_draft(&calendars, Clock::System).unwrap_err(),
        "Title is required"
    );

    event.title = "Stand-up".into();
    let mut cleared = EventForm::from_event(&event, &calendars, Clock::System);
    cleared.title.clear();
    assert_eq!(
        cleared.to_draft(&calendars, Clock::System).unwrap_err(),
        "Title is required"
    );
}

#[tokio::test]
async fn a_floating_event_saves_without_a_zone_until_the_user_picks_one() {
    let (calendars, mut event) = mock_standup().await;
    event.time_zone = "Europe/Berlin".into();
    event.time_zone_provenance = TimeZoneProvenance::HelperFallback;
    let form = EventForm::from_event(&event, &calendars, Clock::System);
    let (draft, _, _) = form.to_draft(&calendars, Clock::System).unwrap();
    assert_eq!(draft.time_zone, "");

    let mut picked = EventForm::from_event(&event, &calendars, Clock::System);
    picked.time_zone = "America/New_York".into();
    let (draft, _, _) = picked.to_draft(&calendars, Clock::System).unwrap();
    assert_eq!(draft.time_zone, "America/New_York");

    event.time_zone_provenance = TimeZoneProvenance::ExplicitEvent;
    let explicit = EventForm::from_event(&event, &calendars, Clock::System);
    let (draft, _, _) = explicit.to_draft(&calendars, Clock::System).unwrap();
    assert_eq!(draft.time_zone, "Europe/Berlin");
}
