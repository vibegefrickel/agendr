use super::*;

#[test]
fn recurrence_end_fields_follow_structured_state_and_keep_cursor_valid() {
    let calendars = vec![CalendarInfo {
        id: "work".into(),
        source_id: "mock-work".into(),
        permissions: CalendarPermissions::default(),
        title: "Work".into(),
        account: String::new(),
        provider: String::new(),
        color: "#336699".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    }];
    let mut form = EventForm::new(
        0,
        &calendars,
        Clock::System.today(),
        9 * 60,
        60,
        Clock::System,
    );
    let rule = RecurrenceRule {
        frequency: RecurrenceFrequency::Weekly,
        interval: 1,
        days_of_week: vec!["MO".into()],
        occurrence_count: None,
        end_date: None,
    };
    form.recurrence = RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(rule));

    let fields = form.visible_fields();
    assert!(fields.contains(&FormField::Weekdays));
    assert!(fields.contains(&FormField::RecurrenceEnds));
    assert!(!fields.contains(&FormField::RecurrenceEndDate));
    assert!(!fields.contains(&FormField::RecurrenceOccurrences));

    let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
        unreachable!();
    };
    data.end_mode = RecurrenceEndMode::OnDate;
    let fields = form.visible_fields();
    assert!(fields.contains(&FormField::Weekdays));
    assert!(fields.contains(&FormField::RecurrenceEndDate));
    assert!(!fields.contains(&FormField::RecurrenceOccurrences));
    form.selected = fields
        .iter()
        .position(|field| *field == FormField::RecurrenceEndDate)
        .unwrap();

    let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
        unreachable!();
    };
    data.end_mode = RecurrenceEndMode::Never;
    form.normalize_cursor();
    let fields = form.visible_fields();
    assert!(form.selected < fields.len());
    assert_ne!(form.field(), FormField::RecurrenceEndDate);

    let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
        unreachable!();
    };
    data.end_mode = RecurrenceEndMode::AfterOccurrences;
    let fields = form.visible_fields();
    assert!(fields.contains(&FormField::RecurrenceOccurrences));
    assert!(!fields.contains(&FormField::RecurrenceEndDate));

    let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
        unreachable!();
    };
    data.end_mode = RecurrenceEndMode::InvalidExisting;
    let fields = form.visible_fields();
    assert!(fields.contains(&FormField::RecurrenceEnds));
    assert!(!fields.contains(&FormField::RecurrenceEndDate));
    assert!(!fields.contains(&FormField::RecurrenceOccurrences));

    form.recurrence = RecurrenceEditorState::Unsupported {
        original_rules: Vec::new(),
        summary: "Custom recurrence".into(),
    };
    let fields = form.visible_fields();
    assert!(!fields.contains(&FormField::RecurrenceEnds));
    assert!(!fields.contains(&FormField::RecurrenceEndDate));
    assert!(!fields.contains(&FormField::RecurrenceOccurrences));
}

#[test]
fn recurrence_end_mode_cycles_without_mutating_the_rule_or_buffers() {
    let rule = RecurrenceRule {
        frequency: RecurrenceFrequency::Daily,
        interval: 1,
        days_of_week: vec![],
        occurrence_count: None,
        end_date: None,
    };
    let mut data = RecurrenceEditorData::from_rule(rule);
    data.end_date_buffer = "2030-01-31".into();
    data.occurrence_count_buffer = "12".into();

    data.cycle_end_mode(1);
    assert_eq!(data.end_mode, RecurrenceEndMode::OnDate);
    data.cycle_end_mode(1);
    assert_eq!(data.end_mode, RecurrenceEndMode::AfterOccurrences);
    data.cycle_end_mode(1);
    assert_eq!(data.end_mode, RecurrenceEndMode::Never);
    assert_eq!(data.end_date_buffer.text(), "2030-01-31");
    assert_eq!(data.occurrence_count_buffer.text(), "12");
    assert_eq!(data.rule.end_date, None);
    assert_eq!(data.rule.occurrence_count, None);

    data.end_mode = RecurrenceEndMode::InvalidExisting;
    data.cycle_end_mode(1);
    assert_eq!(data.end_mode, RecurrenceEndMode::Never);
    data.end_mode = RecurrenceEndMode::InvalidExisting;
    data.cycle_end_mode(-1);
    assert_eq!(data.end_mode, RecurrenceEndMode::AfterOccurrences);
}

#[test]
fn changing_ends_marks_the_form_dirty_but_navigation_does_not() {
    let calendar = CalendarInfo {
        id: "work".into(),
        source_id: "mock-work".into(),
        permissions: CalendarPermissions::default(),
        title: "Work".into(),
        account: String::new(),
        provider: String::new(),
        color: "#336699".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    };
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars: vec![calendar],
            ..Snapshot::default()
        },
    );
    let mut form = EventForm::new(
        0,
        &app.snapshot.calendars,
        app.active_date,
        9 * 60,
        60,
        app.clock,
    );
    form.recurrence =
        RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(RecurrenceRule {
            frequency: RecurrenceFrequency::Daily,
            interval: 1,
            days_of_week: vec![],
            occurrence_count: None,
            end_date: None,
        }));
    form.selected = form
        .visible_fields()
        .iter()
        .position(|field| *field == FormField::RecurrenceEnds)
        .unwrap();
    app.enter_modal(Modal::Form(Box::new(form)));

    app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
    assert!(app.event_form().unwrap().dirty);
    assert!(
        app.event_form()
            .unwrap()
            .visible_fields()
            .contains(&FormField::RecurrenceEndDate)
    );

    app.event_form_mut().unwrap().dirty = false;
    app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert!(!app.event_form().unwrap().dirty);
    app.handle_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
    assert!(app.event_form().unwrap().dirty);

    app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
    assert_eq!(
        app.event_form().unwrap().field(),
        FormField::RecurrenceOccurrences
    );
    app.event_form_mut().unwrap().dirty = false;
    app.handle_key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
    assert!(app.event_form().unwrap().dirty);
}

#[test]
fn end_date_buffer_validates_without_mutating_the_recurrence_rule() {
    let calendar = CalendarInfo {
        id: "work".into(),
        source_id: "mock-work".into(),
        permissions: CalendarPermissions::default(),
        title: "Work".into(),
        account: String::new(),
        provider: String::new(),
        color: "#336699".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    };
    let mut form = EventForm::new(
        0,
        &[calendar],
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
        9 * 60,
        60,
        Clock::System,
    );
    form.recurrence =
        RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(RecurrenceRule {
            frequency: RecurrenceFrequency::Daily,
            interval: 1,
            days_of_week: vec![],
            occurrence_count: None,
            end_date: None,
        }));
    let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
        unreachable!();
    };
    data.end_mode = RecurrenceEndMode::OnDate;
    form.selected = form
        .visible_fields()
        .iter()
        .position(|field| *field == FormField::RecurrenceEndDate)
        .unwrap();

    for character in "2026-12-".chars() {
        form.push(character, Clock::System);
    }
    let RecurrenceEditorState::Structured(data) = &form.recurrence else {
        unreachable!();
    };
    assert_eq!(data.end_date_buffer.text(), "2026-12-");
    assert_eq!(data.validated_end_date, None);
    assert_eq!(data.rule.end_date, None);

    for character in "31".chars() {
        form.push(character, Clock::System);
    }
    let RecurrenceEditorState::Structured(data) = &form.recurrence else {
        unreachable!();
    };
    assert_eq!(
        data.validated_end_date,
        Some(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap())
    );
    assert_eq!(data.rule.end_date, None);
    assert_eq!(form.value(&[]), "2026-12-31");
    assert!(form.recurrence.summary().contains("Until 31 Dec 2026"));
}

#[test]
fn invalid_or_early_end_date_stays_buffered_and_is_rejected_on_save() {
    let calendar = CalendarInfo {
        id: "work".into(),
        source_id: "mock-work".into(),
        permissions: CalendarPermissions::default(),
        title: "Work".into(),
        account: String::new(),
        provider: String::new(),
        color: "#336699".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    };
    let mut form = EventForm::new(
        0,
        std::slice::from_ref(&calendar),
        NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
        9 * 60,
        60,
        Clock::System,
    );
    form.title = "Planning".into();
    form.recurrence =
        RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(RecurrenceRule {
            frequency: RecurrenceFrequency::Daily,
            interval: 1,
            days_of_week: vec![],
            occurrence_count: None,
            end_date: None,
        }));
    let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
        unreachable!();
    };
    data.end_mode = RecurrenceEndMode::OnDate;
    form.selected = form
        .visible_fields()
        .iter()
        .position(|field| *field == FormField::RecurrenceEndDate)
        .unwrap();

    for character in "2026-02-30".chars() {
        form.push(character, Clock::System);
    }
    let RecurrenceEditorState::Structured(data) = &form.recurrence else {
        unreachable!();
    };
    assert_eq!(data.validated_end_date, None);
    assert_eq!(data.end_date_buffer.text(), "2026-02-30");

    for _ in 0..10 {
        form.backspace(Clock::System);
    }
    for character in "2026-11-30".chars() {
        form.push(character, Clock::System);
    }
    let RecurrenceEditorState::Structured(data) = &form.recurrence else {
        unreachable!();
    };
    assert_eq!(data.validated_end_date, None);
    assert_eq!(data.end_date_buffer.text(), "2026-11-30");
    assert!(form.to_draft(&[calendar], Clock::System).is_err());
}

#[test]
fn switching_end_modes_preserves_the_end_date_buffer() {
    let mut data = RecurrenceEditorData::from_rule(RecurrenceRule {
        frequency: RecurrenceFrequency::Daily,
        interval: 1,
        days_of_week: vec![],
        occurrence_count: None,
        end_date: None,
    });
    data.end_mode = RecurrenceEndMode::OnDate;
    data.end_date_buffer = "2026-12-31".into();
    data.refresh_end_date_validation(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());

    data.cycle_end_mode(1);
    assert_eq!(data.end_mode, RecurrenceEndMode::AfterOccurrences);
    data.cycle_end_mode(1);
    assert_eq!(data.end_mode, RecurrenceEndMode::Never);
    data.cycle_end_mode(1);
    assert_eq!(data.end_mode, RecurrenceEndMode::OnDate);
    assert_eq!(data.end_date_buffer.text(), "2026-12-31");
    assert_eq!(
        data.validated_end_date,
        Some(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap())
    );
}

#[test]
fn occurrence_buffer_validates_without_mutating_the_recurrence_rule() {
    let calendar = CalendarInfo {
        id: "work".into(),
        source_id: "mock-work".into(),
        permissions: CalendarPermissions::default(),
        title: "Work".into(),
        account: String::new(),
        provider: String::new(),
        color: "#336699".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    };
    let mut form = EventForm::new(
        0,
        &[calendar],
        Clock::System.today(),
        9 * 60,
        60,
        Clock::System,
    );
    form.recurrence =
        RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(RecurrenceRule {
            frequency: RecurrenceFrequency::Daily,
            interval: 1,
            days_of_week: vec![],
            occurrence_count: None,
            end_date: None,
        }));
    let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
        unreachable!();
    };
    data.end_mode = RecurrenceEndMode::AfterOccurrences;
    form.selected = form
        .visible_fields()
        .iter()
        .position(|field| *field == FormField::RecurrenceOccurrences)
        .unwrap();

    form.push('1', Clock::System);
    let RecurrenceEditorState::Structured(data) = &form.recurrence else {
        unreachable!();
    };
    assert_eq!(data.validated_occurrence_count, Some(1));
    assert_eq!(data.rule.occurrence_count, None);

    form.push('0', Clock::System);
    let RecurrenceEditorState::Structured(data) = &form.recurrence else {
        unreachable!();
    };
    assert_eq!(data.occurrence_count_buffer.text(), "10");
    assert_eq!(data.validated_occurrence_count, Some(10));
    assert_eq!(data.rule.occurrence_count, None);
    assert_eq!(form.value(&[]), "10");
    assert!(form.recurrence.summary().contains("For 10 occurrences"));
}

#[test]
fn invalid_occurrence_counts_stay_buffered_and_are_rejected_on_save() {
    let calendar = CalendarInfo {
        id: "work".into(),
        source_id: "mock-work".into(),
        permissions: CalendarPermissions::default(),
        title: "Work".into(),
        account: String::new(),
        provider: String::new(),
        color: "#336699".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    };
    for value in ["", "0", "-1", "abc"] {
        let mut form = EventForm::new(
            0,
            std::slice::from_ref(&calendar),
            Clock::System.today(),
            9 * 60,
            60,
            Clock::System,
        );
        form.title = "Planning".into();
        form.recurrence =
            RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(RecurrenceRule {
                frequency: RecurrenceFrequency::Daily,
                interval: 1,
                days_of_week: vec![],
                occurrence_count: None,
                end_date: None,
            }));
        let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
            unreachable!();
        };
        data.end_mode = RecurrenceEndMode::AfterOccurrences;
        form.selected = form
            .visible_fields()
            .iter()
            .position(|field| *field == FormField::RecurrenceOccurrences)
            .unwrap();
        for character in value.chars() {
            form.push(character, Clock::System);
        }
        let RecurrenceEditorState::Structured(data) = &form.recurrence else {
            unreachable!();
        };
        assert_eq!(data.occurrence_count_buffer.text(), value);
        assert_eq!(data.validated_occurrence_count, None);
        assert!(
            form.to_draft(std::slice::from_ref(&calendar), Clock::System)
                .is_err()
        );
    }
}

#[test]
fn switching_end_modes_preserves_the_occurrence_buffer() {
    let mut data = RecurrenceEditorData::from_rule(RecurrenceRule {
        frequency: RecurrenceFrequency::Weekly,
        interval: 2,
        days_of_week: vec!["MO".into()],
        occurrence_count: None,
        end_date: None,
    });
    data.end_mode = RecurrenceEndMode::AfterOccurrences;
    data.occurrence_count_buffer = "5".into();
    data.refresh_occurrence_count_validation();

    data.cycle_end_mode(-1);
    assert_eq!(data.end_mode, RecurrenceEndMode::OnDate);
    data.cycle_end_mode(1);
    assert_eq!(data.end_mode, RecurrenceEndMode::AfterOccurrences);
    assert_eq!(data.occurrence_count_buffer.text(), "5");
    assert_eq!(data.validated_occurrence_count, Some(5));
}

#[test]
fn an_until_date_keeps_the_occurrence_on_that_local_day() {
    let berlin = chrono_tz::Europe::Berlin;
    let rule = saved_until_rule(berlin, "2026-11-10");
    let last_occurrence = berlin.with_ymd_and_hms(2026, 11, 10, 9, 0, 0).unwrap();
    assert!(rule.end_date.unwrap() >= last_occurrence);
    let next_day = berlin.with_ymd_and_hms(2026, 11, 11, 0, 0, 0).unwrap();
    assert!(rule.end_date.unwrap() < next_day);

    // A zone west of UTC reads the same date back, so that a second save keeps the end.
    let los_angeles = chrono_tz::America::Los_Angeles;
    let rule = saved_until_rule(los_angeles, "2026-11-10");
    let event: crate::model::Event = serde_json::from_value(serde_json::json!({
        "id": "repeating",
        "calendarId": "work",
        "title": "Planning",
        "start": "2026-11-03T17:00:00Z",
        "end": "2026-11-03T18:00:00Z",
        "timeZone": "America/Los_Angeles",
        "hasRecurrence": true,
        "recurrence": [rule],
    }))
    .unwrap();
    let clock = Clock::Fixed(los_angeles.with_ymd_and_hms(2026, 11, 3, 8, 0, 0).unwrap());
    let form = EventForm::from_event(&event, &[], clock);
    let RecurrenceEditorState::Structured(data) = &form.recurrence else {
        panic!("a daily rule must open in the structured editor");
    };
    assert_eq!(data.end_date_buffer.text(), "2026-11-10");
}

#[test]
fn a_rule_with_a_date_and_a_count_loads_as_an_invalid_end() {
    let mut rule = plain_rule(RecurrenceFrequency::Daily, 1, &[]);
    rule.end_date = Some(Utc.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap());
    rule.occurrence_count = Some(3);
    let RecurrenceEditorState::Structured(data) =
        RecurrenceEditorState::from_rules_in(&[rule], UTC_ZONE)
    else {
        panic!("a rule with two ends is structured");
    };
    assert_eq!(data.end_mode, RecurrenceEndMode::InvalidExisting);
    assert_eq!(data.end_date_buffer.text(), "2026-12-24");
    assert_eq!(data.occurrence_count_buffer.text(), "3");
}

#[test]
fn summary_appends_the_end_only_when_it_is_valid() {
    let mut rule = plain_rule(RecurrenceFrequency::Daily, 1, &[]);
    rule.end_date = Some(Utc.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap());
    let state = RecurrenceEditorState::from_rules_in(&[rule], UTC_ZONE);
    assert_eq!(state.summary(), "Repeats every day Until 24 Dec 2026");

    let mut rule = plain_rule(RecurrenceFrequency::Daily, 1, &[]);
    rule.occurrence_count = Some(4);
    let state = RecurrenceEditorState::from_rules_in(&[rule], UTC_ZONE);
    assert_eq!(state.summary(), "Repeats every day For 4 occurrences");

    // A count of 0 is not valid: the summary shows no end.
    let mut rule = plain_rule(RecurrenceFrequency::Daily, 1, &[]);
    rule.occurrence_count = Some(0);
    let state = RecurrenceEditorState::from_rules_in(&[rule], UTC_ZONE);
    let RecurrenceEditorState::Structured(data) = &state else {
        panic!("a rule with a zero count is structured");
    };
    assert_eq!(data.end_mode, RecurrenceEndMode::AfterOccurrences);
    assert_eq!(data.validated_occurrence_count, None);
    assert_eq!(state.summary(), "Repeats every day");

    // A rule with two ends is not valid: the summary shows no end.
    let mut rule = plain_rule(RecurrenceFrequency::Daily, 1, &[]);
    rule.end_date = Some(Utc.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap());
    rule.occurrence_count = Some(4);
    let state = RecurrenceEditorState::from_rules_in(&[rule], UTC_ZONE);
    let RecurrenceEditorState::Structured(data) = &state else {
        panic!("a rule with two ends is structured");
    };
    assert_eq!(data.end_mode, RecurrenceEndMode::InvalidExisting);
    assert_eq!(state.summary(), "Repeats every day");
}

#[test]
fn an_end_date_on_a_day_that_the_zone_skips_is_rejected() {
    // Samoa skipped 2011-12-30 at the date line. 23:59:59 does not exist on that day.
    let apia = ClockZone::Named(chrono_tz::Pacific::Apia);
    let start = NaiveDate::from_ymd_opt(2011, 12, 1).unwrap();
    let mut data = RecurrenceEditorData::from_rule(plain_rule(RecurrenceFrequency::Daily, 1, &[]));
    data.end_mode = RecurrenceEndMode::OnDate;
    data.end_date_buffer = "2011-12-30".into();
    assert_eq!(
        data.to_rule(start, apia),
        Err(RecurrenceValidationError::InvalidEndDate)
    );
    data.end_date_buffer = "2011-12-31".into();
    assert!(data.to_rule(start, apia).is_ok());
}

#[test]
fn an_end_date_covers_the_end_of_the_local_day() {
    let start = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let mut data = RecurrenceEditorData::from_rule(plain_rule(RecurrenceFrequency::Daily, 1, &[]));
    data.end_mode = RecurrenceEndMode::OnDate;
    data.end_date_buffer = "2026-12-24".into();
    let rule = data.to_rule(start, UTC_ZONE).unwrap();
    assert_eq!(
        rule.end_date,
        Some(Utc.with_ymd_and_hms(2026, 12, 24, 23, 59, 59).unwrap())
    );
}
