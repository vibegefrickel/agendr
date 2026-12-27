use super::*;
use crate::test_time::{berlin, utc, zoned};

#[tokio::test]
async fn duplicate_copies_lossless_relative_and_absolute_alarms_into_create_payload() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut event = backend
        .events(
            Timestamp::now() - SignedDuration::from_hours(24),
            Timestamp::now() + SignedDuration::from_hours(24),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == "mock-standup")
        .unwrap();
    let instant = utc(2026, 9, 1, 12, 0, 0);
    event.alarms.push(Alarm {
        relative_seconds: None,
        absolute_date: Some(instant),
        is_editable: true,
    });
    let form = EventForm::duplicate_from(&event, &calendars, &Clock::System);
    let (draft, _, mutation) = form.to_draft(&calendars, &Clock::System).unwrap();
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
    let form = EventForm::duplicate_from(&event, &calendars, &Clock::System);
    let (draft, _, _) = form.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(
        draft.time,
        EventTimeInput::AllDay {
            start_date: date(2026, 9, 10),
            end_date_exclusive: date(2026, 9, 13),
        }
    );
    let _created = backend.create_event(draft).await.unwrap();
    assert_eq!(
        backend.last_created_time(),
        Some(EventTimeInput::AllDay {
            start_date: date(2026, 9, 10),
            end_date_exclusive: date(2026, 9, 13),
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
    let form = EventForm::duplicate_from(&event, &calendars, &Clock::System);
    assert!(
        form.to_draft(&calendars, &Clock::System)
            .unwrap_err()
            .contains("Cannot safely duplicate legacy all-day")
    );
    assert_eq!(backend.last_created_time(), None);
}

#[tokio::test]
async fn an_all_day_duplicate_saves_the_edited_dates() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let event = september_event(&backend, "mock-all-day-multi").await;
    let mut form = EventForm::duplicate_from(&event, &calendars, &Clock::System);
    form.start = "2026-10-05".into();
    form.end = "2026-10-07".into();
    let (draft, _, _) = form.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(
        draft.time,
        EventTimeInput::AllDay {
            start_date: date(2026, 10, 5),
            end_date_exclusive: date(2026, 10, 8),
        }
    );
}

#[tokio::test]
async fn a_timed_duplicate_switched_to_all_day_saves_its_dates() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let day = event.start.to_zoned_datetime(app.clock.zone()).date();
    app.begin_duplicate_event(&event);
    select_form_field(&mut app, FormField::AllDay);
    app.handle_key(key(' '));
    let form = app.event_form().unwrap();
    assert!(form.all_day);
    let (draft, _, _) = form.to_draft(&app.snapshot.calendars, &app.clock).unwrap();
    assert_eq!(
        draft.time,
        EventTimeInput::AllDay {
            start_date: day,
            end_date_exclusive: day.tomorrow().unwrap(),
        }
    );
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
    event.all_day_start_date = Some(date(2026, 3, 28));
    event.all_day_end_date_exclusive = Some(date(2026, 3, 31));
    let form = EventForm::duplicate_from(&event, &calendars, &Clock::System);
    let (draft, _, _) = form.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(
        draft.time.as_all_day_range(),
        Some((date(2026, 3, 28), date(2026, 3, 31),))
    );
}

#[tokio::test]
async fn event_form_create_all_day_uses_floating_dates_and_preserves_fields() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut form = EventForm::new(0, &calendars, date(2026, 9, 10), 9 * 60, 60, &Clock::System);
    form.title = "Conference".into();
    form.location = "Berlin".into();
    form.notes = "Bring badge".into();
    form.all_day = true;
    form.start = "2026-09-10".into();
    form.end = "2026-09-12".into();
    let (draft, _, _) = form.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(
        draft.time,
        EventTimeInput::AllDay {
            start_date: date(2026, 9, 10),
            end_date_exclusive: date(2026, 9, 13),
        }
    );
    assert_eq!(draft.location, "Berlin");
    assert_eq!(draft.notes, "Bring badge");
    let created = backend.create_event(draft).await.unwrap();
    assert_eq!(
        created.all_day_date_range(),
        Some((date(2026, 9, 10), date(2026, 9, 13),))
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
        let mut form = EventForm::new(0, &calendars, date(2026, 9, 10), 9 * 60, 60, &Clock::System);
        form.title = "All-day".into();
        form.all_day = true;
        form.start = start.into();
        form.end = end.into();
        let (draft, _, _) = form.to_draft(&calendars, &Clock::System).unwrap();
        assert_eq!(
            draft.time.as_all_day_range(),
            Some((
                Date::strptime("%Y-%m-%d", start).unwrap(),
                Date::strptime("%Y-%m-%d", exclusive).unwrap(),
            ))
        );
    }
}

#[tokio::test]
async fn event_form_create_all_day_rejects_reversed_dates_without_backend_mutation() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut form = EventForm::new(0, &calendars, date(2026, 9, 10), 9 * 60, 60, &Clock::System);
    form.title = "Invalid all-day".into();
    form.all_day = true;
    form.start = "2026-09-12".into();
    form.end = "2026-09-10".into();
    form.to_draft(&calendars, &Clock::System).unwrap_err();
    assert_eq!(backend.last_created_time(), None);
}

#[tokio::test]
async fn event_form_timed_create_retains_instant_input_behavior() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut form = EventForm::new(0, &calendars, date(2026, 9, 10), 9 * 60, 60, &Clock::System);
    form.title = "Timed".into();
    form.start = "2026-09-10 09:00".into();
    form.end = "2026-09-10 10:00".into();
    let (draft, _, _) = form.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(
        draft.time.as_timed_range(),
        Some((
            parse_local("2026-09-10 09:00", &TimeZone::system()).unwrap(),
            parse_local("2026-09-10 10:00", &TimeZone::system()).unwrap(),
        ))
    );
}

#[tokio::test]
async fn unified_editor_tracks_create_edit_and_duplicate_origins() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let event = backend
        .events(
            Timestamp::now() - SignedDuration::from_hours(24),
            Timestamp::now() + SignedDuration::from_hours(24),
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
        &Clock::System,
    );
    assert_eq!(create.editor_mode, EditorMode::Create);
    let edit = EventForm::from_event(&event, &calendars, &Clock::System);
    assert_eq!(
        edit.editor_mode,
        EditorMode::Edit {
            event_id: event.id.clone()
        }
    );
    let duplicate = EventForm::duplicate_from(&event, &calendars, &Clock::System);
    assert_eq!(
        duplicate.editor_mode,
        EditorMode::Duplicate {
            source_id: event.id
        }
    );
    assert_eq!(duplicate.id, None);
    assert_eq!(duplicate.recurrence, RecurrenceEditorState::None);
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
    let date = event.start.to_zoned_datetime(app.clock.zone()).date();
    app.begin_edit_event(event);
    let timed_start = app.event_form().unwrap().start.text().to_owned();
    select_form_field(&mut app, FormField::AllDay);
    app.handle_key(key(' '));
    assert!(app.event_form().unwrap().all_day);
    assert_eq!(app.event_form().unwrap().start.text(), date.to_string());

    // A switch back gives the timed text of the user again.
    app.handle_key(key(' '));
    assert_eq!(app.event_form().unwrap().start.text(), timed_start);
    app.handle_key(key(' '));

    // The user types a date-only end, as every all-day form shows it.
    let end = date + 1.day();
    app.event_form_mut().unwrap().end = end.to_string().into();
    let (draft, _, time_mutation) = saved_update(&mut app);
    assert_eq!(
        time_mutation,
        EventTimeMutation::ReplaceAllDay {
            start_date: date,
            end_date_exclusive: end + SignedDuration::from_hours(24),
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
        start.to_zoned_datetime(zone).datetime(),
        date(2026, 9, 10).at(9, 0, 0, 0)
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
        absolute_date: Some(event.start - SignedDuration::from_hours(1)),
        is_editable: true,
    }];
    app.begin_edit_event(event);
    select_form_field(&mut app, FormField::Alarms);
    app.handle_key(key('x'));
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

#[tokio::test]
async fn an_untitled_event_saves_without_a_title_but_a_new_event_needs_one() {
    let (calendars, mut event) = mock_standup().await;
    event.title = String::new();
    let edit = EventForm::from_event(&event, &calendars, &Clock::System);
    let (draft, _, _) = edit.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(draft.title, "");

    let duplicate = EventForm::duplicate_from(&event, &calendars, &Clock::System);
    assert_eq!(
        duplicate.to_draft(&calendars, &Clock::System).unwrap_err(),
        "Title is required"
    );

    event.title = "Stand-up".into();
    let mut cleared = EventForm::from_event(&event, &calendars, &Clock::System);
    cleared.title = TextField::default();
    assert_eq!(
        cleared.to_draft(&calendars, &Clock::System).unwrap_err(),
        "Title is required"
    );
}

#[tokio::test]
async fn a_floating_event_saves_without_a_zone_until_the_user_picks_one() {
    let (calendars, mut event) = mock_standup().await;
    event.time_zone = "Europe/Berlin".into();
    event.time_zone_provenance = TimeZoneProvenance::HelperFallback;
    let form = EventForm::from_event(&event, &calendars, &Clock::System);
    let (draft, _, _) = form.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(draft.time_zone, "");

    let mut picked = EventForm::from_event(&event, &calendars, &Clock::System);
    picked.time_zone = "America/New_York".into();
    let (draft, _, _) = picked.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(draft.time_zone, "America/New_York");

    event.time_zone_provenance = TimeZoneProvenance::ExplicitEvent;
    let explicit = EventForm::from_event(&event, &calendars, &Clock::System);
    let (draft, _, _) = explicit.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(draft.time_zone, "Europe/Berlin");
}

/// A change of the form and the error that the save gives for it.
#[tokio::test]
async fn an_unchanged_url_without_slashes_saves_and_a_typed_one_fails() {
    let (calendars, mut event) = mock_standup().await;
    event.url = "mailto:team@example.com".into();
    let mut form = EventForm::from_event(&event, &calendars, &Clock::System);
    form.title = "Renamed".into();
    let (draft, _, _) = form.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(draft.url, "mailto:team@example.com");

    form.url = "mailto:other@example.com".into();
    assert_eq!(
        form.to_draft(&calendars, &Clock::System).unwrap_err(),
        "URL must include a scheme, such as https://"
    );

    // A copy keeps the URL of its source, and its texts still go out trimmed.
    event.title = " Standup ".into();
    let copy = EventForm::duplicate_from(&event, &calendars, &Clock::System);
    let (draft, _, _) = copy.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(draft.url, "mailto:team@example.com");
    assert_eq!(draft.title, "Standup");
}

type DraftErrorCase = (&'static str, fn(&mut EventForm, usize), &'static str);

#[tokio::test]
async fn each_draft_error_names_the_field_that_blocks_the_save() {
    let (calendars, event) = mock_standup().await;
    let read_only = calendars
        .iter()
        .position(|calendar| !calendar.is_writable)
        .unwrap();
    let cases: [DraftErrorCase; 5] = [
        (
            "an edit without a provider identity",
            |form, _| form.id = None,
            "Event provider identity is unavailable; refresh before editing",
        ),
        (
            "a read-only calendar",
            |form, index| form.calendar_index = index,
            "Selected calendar is read-only",
        ),
        (
            "a URL without a scheme",
            |form, _| form.url = "example.com/agenda".into(),
            "URL must include a scheme, such as https://",
        ),
        (
            "an end at the start",
            |form, _| form.end = form.start.clone(),
            "End must be after start",
        ),
        (
            "a misspelled time zone",
            |form, _| form.time_zone = "Europe/Berln".into(),
            "Unknown time zone “Europe/Berln”",
        ),
    ];
    for (case, change, error) in cases {
        let mut form = EventForm::from_event(&event, &calendars, &Clock::System);
        change(&mut form, read_only);
        assert_eq!(
            form.to_draft(&calendars, &Clock::System).unwrap_err(),
            error,
            "{case}"
        );
    }
}

#[tokio::test]
async fn an_all_day_event_with_trusted_dates_keeps_its_time_until_a_date_changes() {
    let (mut app, backend) = app_with_mock_events().await;
    let event = september_event(&backend, "mock-all-day-multi").await;
    app.begin_edit_event(event);
    let (_, _, unchanged) = saved_update(&mut app);
    assert_eq!(unchanged, EventTimeMutation::Preserve);

    // The form shows the inclusive end, so one more day moves the exclusive end by one.
    app.mutation_state = MutationState::Idle;
    open_form_mut(&mut app).end = "2026-09-13".into();
    let (_, _, changed) = saved_update(&mut app);
    assert_eq!(
        changed,
        EventTimeMutation::ReplaceAllDay {
            start_date: date(2026, 9, 10),
            end_date_exclusive: date(2026, 9, 14),
        }
    );
}

#[tokio::test]
async fn a_legacy_all_day_event_keeps_its_time_on_save() {
    let (mut app, backend) = app_with_mock_events().await;
    let event = september_event(&backend, "mock-all-day-legacy").await;
    app.begin_edit_event(event);
    let (draft, _, time_mutation) = saved_update(&mut app);
    assert_eq!(time_mutation, EventTimeMutation::Preserve);
    assert!(matches!(
        draft.time,
        EventTimeInput::LegacyAllDayUnknown { .. }
    ));
}

#[tokio::test]
async fn a_new_form_at_a_local_time_that_does_not_exist_starts_at_nine() {
    let (calendars, _) = mock_standup().await;
    let zone = berlin();
    let clock = Clock::Fixed(zoned(&zone, date(2026, 3, 20).at(14, 5, 0, 0)));
    // The clocks skip 02:00 to 03:00 on 29 March and show 02:00 to 03:00 twice on 25 October.
    for (month, day) in [(3, 29), (10, 25)] {
        let date = date(2026, month, day);
        let form = EventForm::new(0, &calendars, date, 150, 45, &clock);
        assert_eq!(form.start.text(), format!("2026-{month:02}-{day:02} 09:00"));
        assert_eq!(form.end.text(), format!("2026-{month:02}-{day:02} 09:45"));
    }
}

#[tokio::test]
async fn a_save_sends_the_text_fields_byte_equal_to_the_opened_event() {
    let (calendars, mut event) = mock_standup().await;
    event.title = " Review ".into();
    event.location = " Room 1\n".into();
    event.notes = "Join the Teams meeting\n\n".into();
    let mut form = EventForm::from_event(&event, &calendars, &Clock::System);
    let (draft, _, _) = form.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(draft.title, event.title);
    assert_eq!(draft.location, event.location);
    assert_eq!(draft.notes, event.notes);

    form.title = " Renamed ".into();
    let (draft, _, _) = form.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(draft.title, "Renamed", "an edited field goes out trimmed");
    assert_eq!(draft.notes, event.notes, "a title change keeps the notes");
    assert_eq!(draft.location, event.location);
}

#[tokio::test]
async fn a_new_event_and_a_duplicate_trim_their_text_fields() {
    let (calendars, mut event) = mock_standup().await;
    event.title = " Review ".into();
    event.location = " Room 1\n".into();
    event.notes = "Join the Teams meeting\n\n".into();
    let duplicate = EventForm::duplicate_from(&event, &calendars, &Clock::System);
    let (draft, _, _) = duplicate.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(
        (
            draft.title.as_str(),
            draft.location.as_str(),
            draft.notes.as_str()
        ),
        ("Review", "Room 1", "Join the Teams meeting")
    );

    let mut create = EventForm::new(0, &calendars, date(2026, 11, 28), 600, 60, &Clock::System);
    create.title = "Lunch ".into();
    create.location = " Cafe".into();
    create.notes = "Bring cash\n".into();
    let (draft, _, _) = create.to_draft(&calendars, &Clock::System).unwrap();
    assert_eq!(
        (
            draft.title.as_str(),
            draft.location.as_str(),
            draft.notes.as_str()
        ),
        ("Lunch", "Cafe", "Bring cash")
    );
}

#[tokio::test]
async fn an_event_in_the_repeated_autumn_hour_keeps_its_instants_on_save() {
    let (calendars, mut event) = mock_standup().await;
    let zone = berlin();
    let clock = Clock::Fixed(zoned(&zone, date(2026, 10, 24).at(12, 0, 0, 0)));
    // 01:30 UTC is the second 02:30 in Berlin on 25 October 2026.
    event.start = utc(2026, 10, 25, 1, 30, 0);
    event.end = utc(2026, 10, 25, 2, 0, 0);
    let mut form = EventForm::from_event(&event, &calendars, &clock);
    assert_eq!(form.start.text(), "2026-10-25 02:30");
    form.title = "Renamed".into();
    let (draft, _, _) = form.to_draft(&calendars, &clock).unwrap();
    assert_eq!(draft.time.as_timed_range(), Some((event.start, event.end)));

    form.end = "2026-10-25 05:00".into();
    let (draft, _, _) = form.to_draft(&calendars, &clock).unwrap();
    assert_eq!(
        draft.time.as_timed_range(),
        Some((event.start, utc(2026, 10, 25, 4, 0, 0))),
        "a changed end keeps the start in the repeated hour"
    );

    form.end = "2026-10-25 03:00".into();
    form.start = "2026-10-25 01:00".into();
    let (draft, _, _) = form.to_draft(&calendars, &clock).unwrap();
    assert_eq!(
        draft.time.as_timed_range(),
        Some((utc(2026, 10, 24, 23, 0, 0), event.end)),
        "a changed text gets a new parse"
    );
}

#[tokio::test]
async fn a_zero_length_event_saves_a_new_title_and_keeps_its_time() {
    let (mut app, _) = app_with_mock_events().await;
    let event = {
        let event = app
            .snapshot
            .events
            .iter_mut()
            .find(|event| event.id == "mock-review")
            .unwrap();
        event.end = event.start;
        event.clone()
    };
    app.begin_edit_event(event.clone());
    let (calendars, clock) = (app.snapshot.calendars.clone(), app.clock.clone());
    let form = app.event_form_mut().unwrap();
    form.title = "Renamed".into();
    let (draft, _, _) = form.to_draft(&calendars, &clock).unwrap();
    assert_eq!(draft.title, "Renamed");
    assert_eq!(
        draft.time,
        EventTimeInput::Timed {
            start: event.start,
            end: event.start,
        }
    );
    assert_eq!(form.time_mutation(), Ok(EventTimeMutation::Preserve));

    // `Preserve` skips the zone, so a zone change gets an error and not a false success.
    let zone = form.time_zone.text().to_owned();
    form.time_zone = "America/Santiago".into();
    assert_eq!(
        form.to_draft(&calendars, &clock).unwrap_err(),
        "Set an end after the start before you change the time zone of a zero-length event"
    );
    form.time_zone = zone.into();

    // A changed end replaces the time again.
    let end = event.start + SignedDuration::from_mins(30);
    form.end = end
        .to_zoned_datetime(clock.zone())
        .strftime("%Y-%m-%d %H:%M")
        .to_string()
        .into();
    let (draft, _, _) = form.to_draft(&calendars, &clock).unwrap();
    assert_eq!(draft.time.as_timed_range(), Some((event.start, end)));
    assert_eq!(form.time_mutation(), Ok(EventTimeMutation::ReplaceLegacy));
}

#[tokio::test]
async fn a_timed_event_that_ends_at_midnight_switches_to_all_day_without_an_extra_day() {
    // A late evening event and a 24-hour event both end at 00:00 of the next day.
    for start in ["2026-03-10 22:00", "2026-03-10 00:00"] {
        let (mut app, _) = app_with_mock_events().await;
        let event = snapshot_event_of(&app, "mock-review");
        app.begin_edit_event(event);
        let form = app.event_form_mut().unwrap();
        form.start = start.into();
        form.end = "2026-03-11 00:00".into();
        select_form_field(&mut app, FormField::AllDay);
        app.handle_key(key(' '));
        assert_eq!(app.event_form().unwrap().end.text(), "2026-03-10");
        let (_, _, time_mutation) = saved_update(&mut app);
        assert_eq!(
            time_mutation,
            EventTimeMutation::ReplaceAllDay {
                start_date: date(2026, 3, 10),
                end_date_exclusive: date(2026, 3, 11),
            }
        );
    }
}

/// Gives a copy of the snapshot event `id`.
fn snapshot_event_of(app: &App, id: &str) -> Event {
    app.snapshot
        .events
        .iter()
        .find(|event| event.id == id)
        .unwrap()
        .clone()
}

/// Opens the all-day fixture of 10 September 2026 with a daily repeat, under a clock in `zone`.
async fn repeating_all_day_form(zone: &TimeZone) -> (EventForm, Vec<CalendarInfo>, Clock) {
    repeating_form(zone, |_| {}).await
}

/// Opens the all-day fixture of 10 September 2026 after `change`, with a daily repeat, under a
/// clock in `zone`.
async fn repeating_form(
    zone: &TimeZone,
    change: impl FnOnce(&mut Event),
) -> (EventForm, Vec<CalendarInfo>, Clock) {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let mut event = september_event(&backend, "mock-all-day-one").await;
    change(&mut event);
    event.recurrence = vec![RecurrenceRule {
        frequency: RecurrenceFrequency::Daily,
        interval: 1,
        days_of_week: vec![],
        occurrence_count: None,
        end_date: None,
    }];
    let clock = Clock::Fixed(zoned(zone, date(2026, 9, 1).at(12, 0, 0, 0)));
    let form = EventForm::from_event(&event, &calendars, &clock);
    (form, calendars, clock)
}

/// Gives the save error of `form` with a repeat that ends on `end`.
fn save_error_with_repeat_end(
    form: &mut EventForm,
    end: &str,
    calendars: &[CalendarInfo],
    clock: &Clock,
) -> Option<String> {
    let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
        panic!("the repeat rule must be structured");
    };
    data.end_mode = crate::app::recurrence_editor::RecurrenceEndMode::OnDate;
    data.end_date_buffer = end.into();
    form.to_draft(calendars, clock).err()
}

const REPEAT_END_BEFORE_START: &str = "Repeat end date must be on or after the event start date";

#[tokio::test]
async fn the_repeat_end_check_reads_the_moved_dates_of_an_all_day_event() {
    let (mut form, calendars, clock) = repeating_all_day_form(&berlin()).await;
    form.start = "2026-09-20".into();
    form.end = "2026-09-20".into();
    assert_eq!(
        save_error_with_repeat_end(&mut form, "2026-09-15", &calendars, &clock).as_deref(),
        Some(REPEAT_END_BEFORE_START)
    );
    assert_eq!(
        save_error_with_repeat_end(&mut form, "2026-09-20", &calendars, &clock),
        None
    );
}

#[tokio::test]
async fn the_repeat_end_check_reads_the_all_day_dates_west_of_utc() {
    let new_york = TimeZone::get("America/New_York").unwrap();
    let (mut form, calendars, clock) = repeating_all_day_form(&new_york).await;
    assert_eq!(form.start.text(), "2026-09-10");
    assert_eq!(
        save_error_with_repeat_end(&mut form, "2026-09-09", &calendars, &clock).as_deref(),
        Some(REPEAT_END_BEFORE_START)
    );
    assert_eq!(
        save_error_with_repeat_end(&mut form, "2026-09-10", &calendars, &clock),
        None
    );
}

#[tokio::test]
async fn the_repeat_end_check_reads_a_timed_start_in_the_event_zone() {
    let (mut form, calendars, clock) = repeating_form(&berlin(), |event| {
        event.all_day = false;
        event.all_day_start_date = None;
        event.all_day_end_date_exclusive = None;
        event.start = utc(2026, 9, 10, 6, 0, 0);
        event.end = utc(2026, 9, 10, 7, 0, 0);
        event.time_zone = "America/Los_Angeles".into();
    })
    .await;
    // 08:00 in Berlin is 23:00 of 9 September in Los Angeles.
    form.start = "2026-09-10 08:00".into();
    form.end = "2026-09-10 09:00".into();
    form.time_zone = "America/Los_Angeles".into();
    assert_eq!(
        save_error_with_repeat_end(&mut form, "2026-09-08", &calendars, &clock).as_deref(),
        Some(REPEAT_END_BEFORE_START)
    );
    assert_eq!(
        save_error_with_repeat_end(&mut form, "2026-09-09", &calendars, &clock),
        None
    );
}

#[tokio::test]
async fn a_changed_url_with_a_space_does_not_save() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event_of(&app, "mock-review");
    app.begin_edit_event(event);
    let calendars = app.snapshot.calendars.clone();
    let clock = app.clock.clone();
    let form = app.event_form_mut().unwrap();
    form.url = "https://meet example.com/abc".into();
    assert_eq!(
        form.to_draft(&calendars, &clock).err().as_deref(),
        Some("URL must not contain spaces")
    );
}
