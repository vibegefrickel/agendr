use super::*;

#[test]
fn parses_relative_and_absolute_alarms() {
    let alarms = parse_alarms("15m, 1d, @2026-09-01T12:00:00Z").unwrap();
    assert_eq!(alarms[0].relative_seconds, Some(-900));
    assert_eq!(alarms[1].relative_seconds, Some(-86400));
    assert!(alarms[2].absolute_date.is_some());
}

#[test]
fn an_alarm_that_ends_with_a_multi_byte_character_is_an_error_and_no_panic() {
    for item in ["5ü", "é", "10🕐", "ü"] {
        assert!(parse_alarms(item).is_err(), "{item}");
    }
    assert_eq!(parse_alarms("5M").unwrap()[0].relative_seconds, Some(-300));
}

#[test]
fn alarm_editor_preserves_unchanged_basic_alarms_and_protects_lossy_forms() {
    let basic = Alarm {
        relative_seconds: Some(-900),
        absolute_date: None,
        is_editable: true,
    };
    let state = AlarmEditorState::from_existing(std::slice::from_ref(&basic));
    assert_eq!(
        state.draft_alarms_and_mutation(true).unwrap().1,
        AlarmMutation::Preserve
    );

    let non_minute = Alarm {
        relative_seconds: Some(-630),
        absolute_date: None,
        is_editable: true,
    };
    let protected = AlarmEditorState::from_existing(&[basic, non_minute]);
    assert!(protected.is_protected());
    assert_eq!(
        protected.draft_alarms_and_mutation(true).unwrap().1,
        AlarmMutation::Preserve
    );

    let absolute = Alarm {
        relative_seconds: None,
        absolute_date: Some(Utc::now()),
        is_editable: true,
    };
    assert!(!AlarmEditorState::from_existing(&[absolute]).is_protected());
}

#[test]
fn all_day_relative_alarms_are_protected_while_explicit_absolute_is_allowed() {
    for seconds in [0, -900, -86_400] {
        assert!(
            AlarmEditorState::from_event_alarms(
                &[Alarm {
                    relative_seconds: Some(seconds),
                    absolute_date: None,
                    is_editable: true
                }],
                true,
                TimeZoneProvenance::ExplicitEvent,
            )
            .is_protected()
        );
    }
    let absolute = Alarm {
        relative_seconds: None,
        absolute_date: Some(Utc::now()),
        is_editable: true,
    };
    assert!(
        !AlarmEditorState::from_event_alarms(
            std::slice::from_ref(&absolute),
            true,
            TimeZoneProvenance::ExplicitEvent
        )
        .is_protected()
    );
    assert!(
        AlarmEditorState::from_event_alarms(&[absolute], true, TimeZoneProvenance::HelperFallback)
            .is_protected()
    );
}

#[test]
fn editable_alarm_round_trips_relative_absolute_and_safe_mixed_collections() {
    let instant = Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap();
    let relative = Alarm {
        relative_seconds: Some(-900),
        absolute_date: None,
        is_editable: true,
    };
    let absolute = Alarm {
        relative_seconds: None,
        absolute_date: Some(instant),
        is_editable: true,
    };
    assert_eq!(
        EditableAlarm::from_alarm(&relative).unwrap(),
        EditableAlarm::Relative {
            relative_seconds: -900
        }
    );
    assert_eq!(
        EditableAlarm::from_alarm(&relative)
            .unwrap()
            .to_alarm()
            .unwrap(),
        relative
    );
    assert_eq!(
        EditableAlarm::from_alarm(&absolute).unwrap(),
        EditableAlarm::Absolute { date_time: instant }
    );
    assert_eq!(
        EditableAlarm::from_alarm(&absolute)
            .unwrap()
            .to_alarm()
            .unwrap(),
        absolute
    );

    let state = AlarmEditorState::from_existing(&[relative.clone(), absolute.clone()]);
    let AlarmEditorState::EditableBasic { data } = &state else {
        panic!("lossless mixed collection must be structurally represented");
    };
    assert_eq!(data.alarms.len(), 2);
    assert_eq!(data.to_alarms().unwrap(), vec![relative, absolute]);
    assert_eq!(
        state.draft_alarms_and_mutation(true).unwrap().1,
        AlarmMutation::Preserve
    );
    assert!(
        state
            .display_in_timezone("UTC")
            .contains("1 Sep 2026, 12:00")
    );
}

#[test]
fn invalid_or_provider_marked_absolute_alarms_remain_protected() {
    let instant = Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap();
    for alarm in [
        Alarm {
            relative_seconds: Some(-900),
            absolute_date: Some(instant),
            is_editable: true,
        },
        Alarm {
            relative_seconds: None,
            absolute_date: None,
            is_editable: true,
        },
        Alarm {
            relative_seconds: None,
            absolute_date: Some(instant),
            is_editable: false,
        },
    ] {
        assert!(AlarmEditorState::from_existing(&[alarm]).is_protected());
    }
}

#[test]
fn changed_absolute_alarm_materializes_replace_without_losing_the_instant() {
    let first = Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap();
    let second = Utc.with_ymd_and_hms(2026, 9, 2, 12, 0, 0).unwrap();
    let original = Alarm {
        relative_seconds: None,
        absolute_date: Some(first),
        is_editable: true,
    };
    let mut state = AlarmEditorState::from_existing(&[original]);
    let AlarmEditorState::EditableBasic { data } = &mut state else {
        panic!("basic absolute alarm should be structurally represented");
    };
    data.alarms[0] = EditableAlarm::Absolute { date_time: second };
    assert_eq!(
        state.draft_alarms_and_mutation(true).unwrap().1,
        AlarmMutation::Replace(vec![Alarm {
            relative_seconds: None,
            absolute_date: Some(second),
            is_editable: true,
        }])
    );
}

#[test]
fn absolute_structural_state_does_not_capture_form_navigation_or_escape() {
    let state = AlarmEditorState::from_existing(&[Alarm {
        relative_seconds: None,
        absolute_date: Some(Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap()),
        is_editable: true,
    }]);
    let mut state = state;
    assert!(
        state
            .handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), "UTC")
            .is_none()
    );
    assert!(
        state
            .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), "UTC")
            .is_none()
    );
}

#[test]
fn absolute_alarm_resolution_is_timezone_and_dst_safe() {
    let AbsoluteResolution::Single(instant) =
        resolve_absolute_alarm("2026-09-15", "12:30", "Europe/Berlin").unwrap()
    else {
        panic!("ordinary time must resolve once")
    };
    assert_eq!(
        absolute_edit_buffers(instant, "Europe/Berlin").unwrap(),
        ("2026-09-15".into(), "12:30".into())
    );
    assert_eq!(
        resolve_absolute_alarm("2026-03-29", "02:30", "Europe/Berlin"),
        Err(AlarmValidationError::NonexistentLocalTime)
    );
    let AbsoluteResolution::Ambiguous(first, second) =
        resolve_absolute_alarm("2026-10-25", "02:30", "Europe/Berlin").unwrap()
    else {
        panic!("fall-back time must require a choice")
    };
    assert_ne!(first, second);
}

#[test]
fn alarm_editor_add_edit_delete_and_custom_values_are_structured() {
    let basic = Alarm {
        relative_seconds: Some(-900),
        absolute_date: None,
        is_editable: true,
    };
    let mut state = AlarmEditorState::from_existing(&[basic]);

    // Edit 15m to 30m. Then add a custom 45m alarm through the alarm editor.
    assert!(
        !alarm_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
        )
        .unwrap()
    );
    for character in "\x7f\x7f\x7f30m".chars() {
        let code = if character == '\x7f' {
            KeyCode::Backspace
        } else {
            KeyCode::Char(character)
        };
        alarm_key(&mut state, KeyEvent::new(code, KeyModifiers::NONE)).unwrap();
    }
    assert!(
        alarm_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
        )
        .unwrap()
    );
    assert!(!alarm_key(&mut state, key('a')).unwrap());
    for _ in 0..ALARM_PRESETS.len() - 1 {
        alarm_key(&mut state, key('j')).unwrap();
    }
    assert!(
        !alarm_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
        )
        .unwrap()
    );
    for character in "45m".chars() {
        alarm_key(&mut state, key(character)).unwrap();
    }
    assert!(
        alarm_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
        )
        .unwrap()
    );
    let (alarms, mutation) = state.draft_alarms_and_mutation(true).unwrap();
    assert_eq!(
        alarms
            .iter()
            .map(|alarm| alarm.relative_seconds)
            .collect::<Vec<_>>(),
        vec![Some(-1800), Some(-2700)]
    );
    assert_eq!(mutation, AlarmMutation::Replace(alarms));

    // Delete both entries. The save clears the alarms and does not preserve them.
    assert!(alarm_key(&mut state, key('d')).unwrap());
    assert!(alarm_key(&mut state, key('d')).unwrap());
    assert_eq!(
        state.draft_alarms_and_mutation(true).unwrap().1,
        AlarmMutation::Replace(vec![])
    );
}

#[test]
fn alarm_editor_preserves_semantically_restored_sets_and_rejects_invalid_custom_input() {
    let original = Alarm {
        relative_seconds: Some(-900),
        absolute_date: None,
        is_editable: true,
    };
    let mut state = AlarmEditorState::from_existing(&[original]);
    alarm_key(
        &mut state,
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
    )
    .unwrap();
    for character in "\x7f\x7f\x7f30m".chars() {
        let code = if character == '\x7f' {
            KeyCode::Backspace
        } else {
            KeyCode::Char(character)
        };
        alarm_key(&mut state, KeyEvent::new(code, KeyModifiers::NONE)).unwrap();
    }
    alarm_key(
        &mut state,
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
    )
    .unwrap();
    alarm_key(
        &mut state,
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
    )
    .unwrap();
    for character in "\x7f\x7f\x7f15m".chars() {
        let code = if character == '\x7f' {
            KeyCode::Backspace
        } else {
            KeyCode::Char(character)
        };
        alarm_key(&mut state, KeyEvent::new(code, KeyModifiers::NONE)).unwrap();
    }
    alarm_key(
        &mut state,
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
    )
    .unwrap();
    assert_eq!(
        state.draft_alarms_and_mutation(true).unwrap().1,
        AlarmMutation::Preserve
    );

    let mut empty = AlarmEditorState::from_existing(&[]);
    alarm_key(&mut empty, key('a')).unwrap();
    for _ in 0..ALARM_PRESETS.len() - 1 {
        alarm_key(&mut empty, key('j')).unwrap();
    }
    alarm_key(
        &mut empty,
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
    )
    .unwrap();
    for character in "nonsense".chars() {
        alarm_key(&mut empty, key(character)).unwrap();
    }
    assert!(
        alarm_key(
            &mut empty,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
        )
        .is_err()
    );
    assert!(
        empty
            .display_in_timezone("UTC")
            .contains("Custom: nonsense")
    );
}

#[test]
fn each_validation_error_names_the_rule_that_the_alarm_breaks() {
    let messages = [
        AlarmValidationError::InvalidPayload,
        AlarmValidationError::UnsupportedRelativeOffset,
        AlarmValidationError::InvalidDate,
        AlarmValidationError::InvalidTime,
        AlarmValidationError::InvalidTimeZone,
        AlarmValidationError::NonexistentLocalTime,
        AlarmValidationError::AmbiguousLocalTime,
    ]
    .map(|error| error.to_string());
    assert_eq!(
        messages,
        [
            "Invalid alarm payload",
            "Relative alarms must be at or before the event",
            "Date must use YYYY-MM-DD",
            "Time must use HH:MM",
            "Event time zone is invalid",
            "This local time does not exist",
            "This local time is ambiguous",
        ]
    );
}

#[test]
fn an_empty_or_none_alarm_text_gives_no_alarms_and_a_negative_offset_is_an_error() {
    assert_eq!(parse_alarms("   ").unwrap(), vec![]);
    assert_eq!(parse_alarms("None").unwrap(), vec![]);
    assert_eq!(
        parse_alarms("-5m").unwrap_err(),
        "Alert must be at or before the event: -5m"
    );
}

#[test]
fn a_relative_offset_shows_in_its_largest_whole_unit() {
    assert_eq!(text::relative_duration_text(0), "0m");
    assert_eq!(text::relative_duration_text(-172_800), "2d");
    assert_eq!(text::relative_duration_text(-7_200), "2h");
    assert_eq!(text::relative_duration_text(-5_400), "90m");
}

#[test]
fn the_zone_offset_of_an_unknown_zone_is_the_utc_offset() {
    let instant = Utc.with_ymd_and_hms(2026, 7, 1, 12, 0, 0).unwrap();
    assert_eq!(zone_offset(instant, "Mars/Olympus"), "+0000");
    assert_eq!(zone_offset(instant, "Europe/Berlin"), "+0200");
}

#[test]
fn a_replacement_alarm_needs_exactly_one_of_an_offset_and_an_instant() {
    let instant = Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap();
    let both = Alarm {
        relative_seconds: Some(-300),
        absolute_date: Some(instant),
        is_editable: true,
    };
    let neither = Alarm {
        relative_seconds: None,
        absolute_date: None,
        is_editable: true,
    };
    let absolute = Alarm {
        relative_seconds: None,
        absolute_date: Some(instant),
        is_editable: true,
    };
    assert_eq!(
        validate_replacement_alarms(&[relative_alarm(-300), both]),
        Err("Invalid alarm payload".into())
    );
    assert_eq!(
        validate_replacement_alarms(&[neither]),
        Err("Invalid alarm payload".into())
    );
    assert_eq!(
        validate_replacement_alarms(&[relative_alarm(-300), absolute]),
        Ok(())
    );
    assert_eq!(validate_replacement_alarms(&[]), Ok(()));
}
