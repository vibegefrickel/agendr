use super::*;
use crate::app::recurrence_editor::RecurrenceEndMode;
use crate::test_time::{berlin, zoned};

#[tokio::test]
async fn typing_and_backspace_edit_each_text_field_of_the_form() {
    let mut app = new_form_at(FormField::Title).await;
    let text_of = |form: &EventForm, field: FormField| match field {
        FormField::Title => form.title.text().to_owned(),
        FormField::Start => form.start.text().to_owned(),
        FormField::End => form.end.text().to_owned(),
        FormField::Location => form.location.text().to_owned(),
        FormField::Notes => form.notes.text().to_owned(),
        FormField::Url => form.url.text().to_owned(),
        FormField::TimeZone => form.time_zone.text().to_owned(),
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
    assert_eq!(form.title.text(), "");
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
async fn a_weekly_repeat_on_an_all_day_form_starts_on_the_start_weekday() {
    let mut app = new_form_at(FormField::Recurrence).await;
    let form = open_form_mut(&mut app);
    form.all_day = true;
    // 9 December 2026 is a Wednesday. The fixed clock gives a Thursday as today.
    form.start = "2026-12-09".into();
    form.end = "2026-12-09".into();
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Right);
    assert_eq!(open_form(&app).recurrence.picker_label(), "Weekly");
    assert_eq!(
        open_form(&app).weekday_selection,
        BTreeSet::from([WeekdayCursor::Wednesday])
    );
    assert_eq!(open_form(&app).weekday_cursor, WeekdayCursor::Wednesday);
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
    assert_eq!(repeat_data(&app).end_date_buffer.text(), "2026-09-09");
    assert_eq!(repeat_data(&app).validated_end_date, None);
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Char('0'));
    press(&mut app, KeyCode::Backspace);
    press(&mut app, KeyCode::Char('1'));
    assert_eq!(repeat_data(&app).end_date_buffer.text(), "2026-09-01");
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
        Date::new(2026, 9, 11).ok()
    );

    select_form_field(&mut app, FormField::RecurrenceEnds);
    press(&mut app, KeyCode::Right);
    assert_eq!(
        repeat_data(&app).end_mode,
        RecurrenceEndMode::AfterOccurrences
    );
    select_form_field(&mut app, FormField::RecurrenceOccurrences);
    press(&mut app, KeyCode::Char('3'));
    assert_eq!(repeat_data(&app).occurrence_count_buffer.text(), "3");
    assert_eq!(repeat_data(&app).validated_occurrence_count, Some(3));
    press(&mut app, KeyCode::Backspace);
    assert_eq!(repeat_data(&app).occurrence_count_buffer.text(), "");
    assert_eq!(repeat_data(&app).validated_occurrence_count, None);
    assert_eq!(repeat_data(&app).end_date_buffer.text(), "2026-09-11");
}

#[tokio::test]
async fn the_repeat_end_date_counts_from_the_typed_start_or_else_from_today() {
    // The fixed clock gives today as 10 September 2026.
    for (start, all_day, accepted) in [
        ("2026-09-20 10:00", false, false),
        ("2026-09-20", true, false),
        ("not a date", false, true),
    ] {
        let mut app = daily_form_at(FormField::Start).await;
        let form = open_form_mut(&mut app);
        form.start = start.into();
        form.all_day = all_day;
        select_form_field(&mut app, FormField::RecurrenceEnds);
        press(&mut app, KeyCode::Right);
        select_form_field(&mut app, FormField::RecurrenceEndDate);
        for character in "2026-09-15".chars() {
            press(&mut app, KeyCode::Char(character));
        }
        assert_eq!(
            repeat_data(&app).validated_end_date,
            accepted.then(|| date(2026, 9, 15)),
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
    let text = |app: &App| {
        (
            open_form(app).start.text().to_owned(),
            open_form(app).end.text().to_owned(),
        )
    };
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
    form.start = "2026-09-12".into();
    form.end = "2026-09-13".into();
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
    app.event_form_mut().unwrap().start = "soon".into();
    let end = open_form(&app).end.text().to_owned();
    for all_day in [true, false] {
        press(&mut app, KeyCode::Char(' '));
        assert_eq!(open_form(&app).all_day, all_day);
        assert_eq!(
            (open_form(&app).start.text(), open_form(&app).end.text()),
            ("soon", end.as_str())
        );
    }
}

#[test]
fn a_form_key_without_an_open_form_does_nothing() {
    let mut app = App::with_clock(
        Config::default(),
        Snapshot::default(),
        Clock::Fixed(zoned(&berlin(), date(2026, 9, 10).at(10, 0, 0, 0))),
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
    let before = open_form(&app).title.text().to_owned();
    press(&mut app, KeyCode::Delete);
    app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
    let form = open_form(&app);
    assert_eq!(form.title.text(), before);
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
async fn an_all_day_form_with_an_absolute_alarm_refuses_a_relative_preset() {
    let (mut app, _) = app_with_mock_events().await;
    let mut event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let absolute = Alarm {
        relative_seconds: None,
        absolute_date: Some(event.start - SignedDuration::from_hours(1)),
        is_editable: true,
    };
    event.alarms = vec![absolute.clone()];
    app.begin_edit_event(event);
    select_form_field(&mut app, FormField::AllDay);
    press(&mut app, KeyCode::Char(' '));
    assert!(open_form(&app).all_day);
    select_form_field(&mut app, FormField::Alarms);
    assert!(open_form(&app).alarm_state.allows_all_day_actions());

    press(&mut app, KeyCode::Char('a'));
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Reminders are unavailable for all-day events")
    );
    assert!(open_form(&app).alarm_state.is_browsing());
    assert_eq!(
        open_form(&app).alarm_state.draft_alarms_and_mutation(true),
        Ok((vec![absolute], AlarmMutation::Preserve))
    );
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
        absolute_date: Some(event.start - SignedDuration::from_hours(1)),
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
async fn the_hidden_rows_still_give_a_text_for_the_renderer() {
    let app = new_form_at(FormField::Title).await;
    let calendars = app.snapshot.calendars.clone();
    let mut form = open_form(&app).clone();
    assert_eq!(FormField::Scope.label(), "Edit scope");
    assert_eq!(
        form.value_of(FormField::RecurrenceInterval, &calendars),
        "—"
    );
    assert_eq!(form.value_of(FormField::RecurrenceEnds, &calendars), "");
    assert_eq!(form.value_of(FormField::RecurrenceEndDate, &calendars), "");
    assert_eq!(form.value_of(FormField::Scope, &calendars), "this event");

    form.span = EventSpan::FutureEvents;
    assert_eq!(
        form.value_of(FormField::Scope, &calendars),
        "this and future events"
    );

    form.recurrence = RecurrenceEditorState::Unsupported {
        original_rules: vec![],
        summary: "every 2nd Tuesday".into(),
    };
    assert_eq!(
        form.value_of(FormField::RecurrenceInterval, &calendars),
        "protected"
    );
}

#[tokio::test]
async fn an_existing_rule_with_two_end_conditions_shows_as_invalid() {
    let mut app = daily_form_at(FormField::RecurrenceEnds).await;
    let calendars = app.snapshot.calendars.clone();
    let RecurrenceEditorState::Structured(data) = &mut open_form_mut(&mut app).recurrence else {
        panic!("the repeat rule must be structured");
    };
    data.end_mode = RecurrenceEndMode::InvalidExisting;
    assert_eq!(
        open_form(&app).value_of(FormField::RecurrenceEnds, &calendars),
        "Existing condition is invalid"
    );
    assert_eq!(
        open_form(&app).value(&calendars),
        "Existing condition is invalid"
    );
}
