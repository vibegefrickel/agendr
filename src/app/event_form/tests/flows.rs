use super::*;
use crate::app::recurrence_editor::RecurrenceEndMode;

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

/// Presses `code` without modifiers in the open form.
fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// Gives the open event form.
fn open_form(app: &App) -> &EventForm {
    app.event_form().expect("the event form must stay open")
}

/// Gives the structured repeat rule of the open form.
fn repeat_data(app: &App) -> &crate::app::recurrence_editor::RecurrenceEditorData {
    match &open_form(app).recurrence {
        RecurrenceEditorState::Structured(data) => data,
        other => panic!("the repeat rule must be structured, not {other:?}"),
    }
}

/// Opens a new event on the fixed day and selects `field`.
async fn new_form_at(field: FormField) -> App {
    let mut app = app_on_fixed_day().await;
    app.begin_new_form();
    select_form_field(&mut app, field);
    app
}

/// Opens a new event on the fixed day with a daily rule and selects `field`.
async fn daily_form_at(field: FormField) -> App {
    let mut app = new_form_at(FormField::Recurrence).await;
    press(&mut app, KeyCode::Right);
    assert_eq!(open_form(&app).recurrence.picker_label(), "Daily");
    select_form_field(&mut app, field);
    app
}

#[tokio::test]
async fn typing_and_backspace_edit_each_text_field_of_the_form() {
    let mut app = new_form_at(FormField::Title).await;
    let text_of = |form: &EventForm, field: FormField| match field {
        FormField::Title => form.title.clone(),
        FormField::Start => form.start.clone(),
        FormField::End => form.end.clone(),
        FormField::Location => form.location.clone(),
        FormField::Notes => form.notes.clone(),
        FormField::Url => form.url.clone(),
        FormField::TimeZone => form.time_zone.clone(),
        _ => unreachable!(),
    };
    for field in [
        FormField::Title,
        FormField::Start,
        FormField::End,
        FormField::Location,
        FormField::Notes,
        FormField::Url,
        FormField::TimeZone,
    ] {
        select_form_field(&mut app, field);
        let before = FormField::ALL.map(|other| {
            matches!(
                other,
                FormField::Title
                    | FormField::Start
                    | FormField::End
                    | FormField::Location
                    | FormField::Notes
                    | FormField::Url
                    | FormField::TimeZone
            )
            .then(|| text_of(open_form(&app), other))
        });
        press(&mut app, KeyCode::Char('q'));
        for (other, text) in FormField::ALL.iter().zip(&before) {
            let Some(text) = text else { continue };
            let expected = if *other == field {
                format!("{text}q")
            } else {
                text.clone()
            };
            assert_eq!(&text_of(open_form(&app), *other), &expected, "{field:?}");
        }
        press(&mut app, KeyCode::Backspace);
        assert_eq!(
            text_of(open_form(&app), field),
            before[FormField::ALL
                .iter()
                .position(|other| *other == field)
                .unwrap()]
            .clone()
            .unwrap(),
            "{field:?}"
        );
    }
    assert!(open_form(&app).dirty);
}

#[tokio::test]
async fn typing_on_a_toggle_or_an_arrow_on_a_text_field_changes_nothing() {
    let mut app = new_form_at(FormField::Availability).await;
    press(&mut app, KeyCode::Char('q'));
    press(&mut app, KeyCode::Backspace);
    select_form_field(&mut app, FormField::Title);
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Right);
    let form = open_form(&app);
    assert!(!form.dirty);
    assert_eq!(form.title, "");
    assert_eq!(form.availability, Availability::Busy);
}

#[tokio::test]
async fn the_calendar_arrows_wrap_and_skip_read_only_calendars() {
    let mut app = new_form_at(FormField::Calendar).await;
    let ids = |app: &App| {
        app.snapshot.calendars[open_form(app).calendar_index]
            .id
            .clone()
    };
    assert_eq!(
        app.snapshot
            .calendars
            .iter()
            .map(|calendar| (calendar.id.as_str(), calendar.is_writable))
            .collect::<Vec<_>>(),
        [
            ("work", true),
            ("personal", true),
            ("holidays", false),
            ("calendar-delete-test", true),
            ("shared", true)
        ]
    );
    let mut visited = vec![];
    for code in [
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Left,
        KeyCode::Left,
        KeyCode::Left,
        KeyCode::Right,
    ] {
        press(&mut app, code);
        visited.push(ids(&app));
    }
    assert_eq!(
        visited,
        [
            "personal",
            "calendar-delete-test",
            "personal",
            "work",
            "shared",
            "work"
        ]
    );
    assert!(open_form(&app).dirty);
}

#[tokio::test]
async fn the_availability_arrows_cycle_the_four_editable_values() {
    let mut app = new_form_at(FormField::Availability).await;
    let mut values = vec![];
    for code in [
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Left,
        KeyCode::Char(' '),
    ] {
        press(&mut app, code);
        values.push(open_form(&app).availability);
    }
    assert_eq!(
        values,
        [
            Availability::Free,
            Availability::Tentative,
            Availability::Unavailable,
            Availability::Busy,
            Availability::Unavailable,
            Availability::Busy,
        ]
    );
}

#[tokio::test]
async fn an_availability_without_an_editor_starts_again_at_busy() {
    for code in [KeyCode::Left, KeyCode::Right] {
        let mut app = app_on_fixed_day().await;
        let mut event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        event.availability = Availability::NotSupported;
        app.begin_edit_event(event);
        select_form_field(&mut app, FormField::Availability);
        press(&mut app, code);
        assert_eq!(open_form(&app).availability, Availability::Busy, "{code:?}");
    }
}

#[tokio::test]
async fn the_repeat_interval_steps_by_one_and_stays_at_least_one() {
    let mut app = daily_form_at(FormField::RecurrenceInterval).await;
    let mut intervals = vec![];
    for code in [
        KeyCode::Right,
        KeyCode::Right,
        KeyCode::Left,
        KeyCode::Left,
        KeyCode::Left,
    ] {
        press(&mut app, code);
        intervals.push(repeat_data(&app).rule.interval);
    }
    assert_eq!(intervals, [2, 3, 2, 1, 1]);
}

#[tokio::test]
async fn a_weekly_repeat_starts_on_the_start_weekday_and_space_toggles_days() {
    let mut app = new_form_at(FormField::Recurrence).await;
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Right);
    assert_eq!(open_form(&app).recurrence.picker_label(), "Weekly");
    // FIXED_DAY, 10 September 2026, is a Thursday.
    assert_eq!(
        open_form(&app).weekday_selection,
        BTreeSet::from([WeekdayCursor::Thursday])
    );
    assert_eq!(open_form(&app).weekday_cursor, WeekdayCursor::Thursday);

    select_form_field(&mut app, FormField::Weekdays);
    press(&mut app, KeyCode::Right);
    assert_eq!(open_form(&app).weekday_cursor, WeekdayCursor::Friday);
    press(&mut app, KeyCode::Char(' '));
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Left);
    assert_eq!(open_form(&app).weekday_cursor, WeekdayCursor::Wednesday);
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(
        open_form(&app).weekday_selection,
        BTreeSet::from([WeekdayCursor::Friday])
    );
    assert!(open_form(&app).dirty);

    // A monthly rule has no weekday row, so the selection goes away with it.
    select_form_field(&mut app, FormField::Recurrence);
    press(&mut app, KeyCode::Right);
    assert_eq!(open_form(&app).recurrence.picker_label(), "Monthly");
    assert!(open_form(&app).weekday_selection.is_empty());
    assert!(
        !open_form(&app)
            .visible_fields()
            .contains(&FormField::Weekdays)
    );
}

#[tokio::test]
async fn the_repeat_end_rows_validate_the_typed_date_and_count() {
    let mut app = daily_form_at(FormField::RecurrenceEnds).await;
    press(&mut app, KeyCode::Right);
    assert_eq!(repeat_data(&app).end_mode, RecurrenceEndMode::OnDate);
    select_form_field(&mut app, FormField::RecurrenceEndDate);
    for character in "2026-09-09".chars() {
        press(&mut app, KeyCode::Char(character));
    }
    // The end date must not come before the start date, 10 September 2026.
    assert_eq!(repeat_data(&app).end_date_buffer, "2026-09-09");
    assert_eq!(repeat_data(&app).validated_end_date, None);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Char('0'));
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Char('1'));
    assert_eq!(repeat_data(&app).end_date_buffer, "2026-09-01");
    assert_eq!(repeat_data(&app).validated_end_date, None);
    for character in "\x7f\x7f11".chars() {
        let code = if character == '\x7f' {
            KeyCode::Backspace
        } else {
            KeyCode::Char(character)
        };
        press(&mut app, code);
    }
    assert_eq!(
        repeat_data(&app).validated_end_date,
        NaiveDate::from_ymd_opt(2026, 9, 11)
    );

    select_form_field(&mut app, FormField::RecurrenceEnds);
    press(&mut app, KeyCode::Right);
    assert_eq!(
        repeat_data(&app).end_mode,
        RecurrenceEndMode::AfterOccurrences
    );
    select_form_field(&mut app, FormField::RecurrenceOccurrences);
    press(&mut app, KeyCode::Char('3'));
    assert_eq!(repeat_data(&app).occurrence_count_buffer, "3");
    assert_eq!(repeat_data(&app).validated_occurrence_count, Some(3));
    press(&mut app, KeyCode::Backspace);
    assert_eq!(repeat_data(&app).occurrence_count_buffer, "");
    assert_eq!(repeat_data(&app).validated_occurrence_count, None);
    assert_eq!(repeat_data(&app).end_date_buffer, "2026-09-11");
}

#[tokio::test]
async fn the_repeat_end_date_counts_from_the_typed_start_or_else_from_today() {
    // The fixed clock gives today as 10 September 2026.
    for (start, accepted) in [("2026-09-20 10:00", false), ("not a date", true)] {
        let mut app = daily_form_at(FormField::Start).await;
        app.event_form_mut().unwrap().start = start.into();
        select_form_field(&mut app, FormField::RecurrenceEnds);
        press(&mut app, KeyCode::Right);
        select_form_field(&mut app, FormField::RecurrenceEndDate);
        for character in "2026-09-15".chars() {
            press(&mut app, KeyCode::Char(character));
        }
        assert_eq!(
            repeat_data(&app).validated_end_date,
            accepted.then(|| NaiveDate::from_ymd_opt(2026, 9, 15).unwrap()),
            "{start}"
        );
    }
}

#[tokio::test]
async fn all_day_on_a_new_event_drops_the_relative_alarm_and_all_day_off_restores_it() {
    let mut app = new_form_at(FormField::AllDay).await;
    let timed_alarms = open_form(&app).alarm_state.clone();
    assert_eq!(timed_alarms.display_in_timezone("UTC"), "> 15m before");
    press(&mut app, KeyCode::Char(' '));
    assert!(open_form(&app).all_day);
    assert_eq!(
        open_form(&app).alarm_state,
        AlarmEditorState::from_existing(&[])
    );
    press(&mut app, KeyCode::Char(' '));
    assert!(!open_form(&app).all_day);
    assert_eq!(open_form(&app).alarm_state, timed_alarms);
}

#[tokio::test]
async fn all_day_on_an_edited_event_protects_its_relative_alarm_until_all_day_is_off() {
    let mut app = app_on_fixed_day().await;
    let mut event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    event.alarms = vec![Alarm {
        relative_seconds: Some(-600),
        absolute_date: None,
        is_editable: true,
    }];
    app.begin_edit_event(event);
    let timed_alarms = open_form(&app).alarm_state.clone();
    select_form_field(&mut app, FormField::AllDay);
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(
        open_form(&app).alarm_state,
        AlarmEditorState::ProtectedExisting
    );
    let command = app
        .handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
        .unwrap();
    let AppCommand::Event(EventMutation::Update { alarms, .. }) = &command else {
        panic!("an existing event must save as an update");
    };
    assert_eq!(alarms, &AlarmMutation::Preserve);
    // The provider refuses the save. The form stays open, and the user switches back.
    let session = dispatch_session(&mut app, command);
    app.apply_update(WorkerUpdate::MutationFailed {
        session,
        error: "calendar service is unavailable".into(),
    });
    assert_eq!(app.mutation_state, MutationState::Failed);
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(open_form(&app).alarm_state, timed_alarms);
}

#[tokio::test]
async fn a_legacy_all_day_event_keeps_its_timed_text_across_two_switches() {
    let mut app = app_on_fixed_day().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-all-day-legacy")
        .unwrap()
        .clone();
    app.begin_edit_event(event);
    let text = |app: &App| (open_form(app).start.clone(), open_form(app).end.clone());
    // The legacy fixture spans midnight to midnight UTC, 02:00 to 02:00 in Berlin.
    let opened = ("2026-09-15 02:00".to_owned(), "2026-09-16 02:00".to_owned());
    assert_eq!(text(&app), opened);
    select_form_field(&mut app, FormField::AllDay);
    press(&mut app, KeyCode::Char(' '));
    assert!(!open_form(&app).all_day);
    assert_eq!(text(&app), opened);
    press(&mut app, KeyCode::Char(' '));
    assert!(open_form(&app).all_day);
    assert_eq!(text(&app), opened);
}

#[tokio::test]
async fn a_typed_date_only_range_switches_to_all_day_and_back_to_the_default_hours() {
    let mut app = new_form_at(FormField::AllDay).await;
    let form = app.event_form_mut().unwrap();
    "2026-09-12".clone_into(&mut form.start);
    "2026-09-13".clone_into(&mut form.end);
    let text = |app: &App| (open_form(app).start.clone(), open_form(app).end.clone());
    press(&mut app, KeyCode::Char(' '));
    assert!(open_form(&app).all_day);
    assert_eq!(text(&app), ("2026-09-12".into(), "2026-09-13".into()));
    press(&mut app, KeyCode::Char(' '));
    assert!(!open_form(&app).all_day);
    assert_eq!(
        text(&app),
        ("2026-09-12 09:00".into(), "2026-09-13 10:00".into())
    );
}

#[tokio::test]
async fn the_repeat_arrows_wrap_from_never_to_yearly_and_back() {
    let mut app = new_form_at(FormField::Recurrence).await;
    let mut labels = vec![];
    for code in [KeyCode::Left, KeyCode::Right] {
        press(&mut app, code);
        labels.push(open_form(&app).recurrence.picker_label());
    }
    assert_eq!(labels, ["Yearly", "Never"]);
    assert_eq!(open_form(&app).recurrence, RecurrenceEditorState::None);
    assert_eq!(open_form(&app).field(), FormField::Recurrence);
}

#[tokio::test]
async fn an_unreadable_start_stays_as_typed_across_two_all_day_switches() {
    let mut app = new_form_at(FormField::AllDay).await;
    "soon".clone_into(&mut app.event_form_mut().unwrap().start);
    let end = open_form(&app).end.clone();
    for all_day in [true, false] {
        press(&mut app, KeyCode::Char(' '));
        assert_eq!(open_form(&app).all_day, all_day);
        assert_eq!(
            (open_form(&app).start.as_str(), open_form(&app).end.as_str()),
            ("soon", end.as_str())
        );
    }
}

#[test]
fn a_form_key_without_an_open_form_does_nothing() {
    let mut app = App::with_clock(
        Config::default(),
        Snapshot::default(),
        Clock::Fixed(
            chrono_tz::Europe::Berlin
                .with_ymd_and_hms(2026, 9, 10, 10, 0, 0)
                .unwrap(),
        ),
    );
    let command = app.handle_form(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
    assert!(command.is_none());
    assert_eq!(app.mode(), Mode::Normal);
    assert!(app.status().is_none());
}

#[tokio::test]
async fn keys_without_an_action_leave_the_form_untouched() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    let before = open_form(&app).title.clone();
    press(&mut app, KeyCode::Delete);
    app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
    let form = open_form(&app);
    assert_eq!(form.title, before);
    assert!(!form.dirty);
    assert_eq!(app.mode(), Mode::Form);
}

#[tokio::test]
async fn a_locked_reminder_field_rejects_edits_but_not_navigation() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    open_form_mut(&mut app).all_day = true;
    select_form_field(&mut app, FormField::Alarms);
    assert!(!open_form(&app).alarm_state.allows_all_day_actions());

    press(&mut app, KeyCode::Char('a'));
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Reminders are unavailable for all-day events")
    );
    assert!(!open_form(&app).dirty);

    press(&mut app, KeyCode::BackTab);
    assert_ne!(open_form(&app).field(), FormField::Alarms);
}

#[tokio::test]
async fn an_alarm_editor_error_shows_in_the_status_line_and_keeps_the_form_clean() {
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
    open_form_mut(&mut app).time_zone = "Nowhere/Land".into();

    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Event time zone is invalid")
    );
    assert!(!open_form(&app).dirty);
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
        Clock::Fixed(
            chrono_tz::Europe::Berlin
                .with_ymd_and_hms(2026, 9, 10, 10, 0, 0)
                .unwrap(),
        ),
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

/// Gives the open event form for a change.
fn open_form_mut(app: &mut App) -> &mut EventForm {
    app.event_form_mut().expect("the event form must stay open")
}
