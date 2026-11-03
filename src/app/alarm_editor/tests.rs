use super::{
    text::{AbsoluteResolution, absolute_edit_buffers, resolve_absolute_alarm},
    *,
};
use crate::app::test_support::key;
use chrono::TimeZone;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn alarm_key(state: &mut AlarmEditorState, key: KeyEvent) -> Result<bool, String> {
    state
        .handle_key(key, "UTC")
        .expect("alarm key should be handled")
}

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

    // Edit 15m to 30m. Then add a custom 45m alarm through the parser of Quick Add.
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

/// Gives a key without modifiers.
fn press(code: KeyCode) -> KeyEvent {
    KeyEvent::new(code, KeyModifiers::NONE)
}

/// Gives the alarm list of an editable state.
fn editable_data(state: &AlarmEditorState) -> &EditableAlarmData {
    match state {
        AlarmEditorState::NoAlarms { data } | AlarmEditorState::EditableBasic { data } => data,
        AlarmEditorState::ProtectedExisting => panic!("the state must be editable"),
    }
}

/// Gives an editable alarm that fires `relative_seconds` before the event.
fn relative_alarm(relative_seconds: i64) -> Alarm {
    Alarm {
        relative_seconds: Some(relative_seconds),
        absolute_date: None,
        is_editable: true,
    }
}

/// Opens the date and time input of one absolute alarm at 12:00 UTC on 1 September 2026.
fn absolute_edit_in_berlin() -> AlarmEditorState {
    let mut state = AlarmEditorState::from_existing(&[Alarm {
        relative_seconds: None,
        absolute_date: Some(Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap()),
        is_editable: true,
    }]);
    assert_eq!(
        state.handle_key(press(KeyCode::Enter), "Europe/Berlin"),
        Some(Ok(false))
    );
    state
}

/// Types `text` into the open step. A `\x7f` is a Backspace.
fn type_text(state: &mut AlarmEditorState, text: &str, time_zone: &str) {
    for character in text.chars() {
        let code = if character == '\x7f' {
            KeyCode::Backspace
        } else {
            KeyCode::Char(character)
        };
        assert!(state.handle_key(press(code), time_zone).is_some(), "{text}");
    }
}

#[test]
fn browse_keys_move_the_selection_and_wrap_in_both_directions() {
    let mut state = AlarmEditorState::from_existing(&[
        relative_alarm(-300),
        relative_alarm(-900),
        relative_alarm(-3600),
    ]);
    let mut selections = vec![];
    for code in [
        KeyCode::Char('j'),
        KeyCode::Down,
        KeyCode::Char('j'),
        KeyCode::Char('k'),
        KeyCode::Up,
    ] {
        assert_eq!(alarm_key(&mut state, press(code)), Ok(false), "{code:?}");
        selections.push(editable_data(&state).selected);
    }
    assert_eq!(selections, [1, 2, 0, 2, 1]);
    assert_eq!(
        state.display_in_timezone("UTC"),
        "5m before · > 15m before · 1h before"
    );
    // The form owns every other key of the list, for example its navigation and Esc.
    for code in [KeyCode::Char('x'), KeyCode::Tab, KeyCode::Esc] {
        assert_eq!(state.handle_key(press(code), "UTC"), None, "{code:?}");
    }
}

#[test]
fn an_empty_list_leaves_the_delete_edit_and_move_keys_to_the_form() {
    let mut state = AlarmEditorState::from_existing(&[]);
    for code in [
        KeyCode::Char('d'),
        KeyCode::Enter,
        KeyCode::Char('j'),
        KeyCode::Down,
        KeyCode::Char('k'),
        KeyCode::Up,
    ] {
        assert_eq!(state.handle_key(press(code), "UTC"), None, "{code:?}");
    }
    assert_eq!(state.display_in_timezone("UTC"), "None · a add alarm");
}

#[test]
fn delete_removes_the_selected_alarm_and_keeps_the_selection_in_the_list() {
    let mut state = AlarmEditorState::from_existing(&[
        relative_alarm(-300),
        relative_alarm(-900),
        relative_alarm(-3600),
    ]);
    alarm_key(&mut state, key('k')).unwrap();
    assert_eq!(alarm_key(&mut state, key('d')), Ok(true));
    assert_eq!(state.display_in_timezone("UTC"), "5m before · > 15m before");
    alarm_key(&mut state, key('k')).unwrap();
    assert_eq!(alarm_key(&mut state, key('d')), Ok(true));
    assert_eq!(state.display_in_timezone("UTC"), "> 15m before");
}

#[test]
fn esc_leaves_each_step_and_keeps_the_alarms() {
    let mut state = AlarmEditorState::from_existing(&[relative_alarm(-900)]);
    let before = editable_data(&state).alarms.clone();
    alarm_key(&mut state, key('a')).unwrap();
    assert_eq!(alarm_key(&mut state, press(KeyCode::Esc)), Ok(false));
    assert_eq!(editable_data(&state).interaction, AlarmInteraction::Browse);

    alarm_key(&mut state, press(KeyCode::Enter)).unwrap();
    type_text(&mut state, "\x7f\x7f\x7f2h", "UTC");
    assert_eq!(alarm_key(&mut state, press(KeyCode::Esc)), Ok(false));
    assert_eq!(editable_data(&state).interaction, AlarmInteraction::Browse);
    assert_eq!(editable_data(&state).alarms, before);
}

#[test]
fn preset_keys_wrap_and_enter_adds_the_chosen_offset_as_the_selected_alarm() {
    let mut state = AlarmEditorState::from_existing(&[relative_alarm(-900)]);
    assert_eq!(alarm_key(&mut state, key('a')), Ok(false));
    assert_eq!(
        state.display_in_timezone("UTC"),
        "Add: At event time (j/k choose · Enter select · Esc cancel)"
    );
    let mut labels = vec![];
    for code in [
        KeyCode::Char('k'),
        KeyCode::Char('k'),
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::Char('j'),
        KeyCode::Char('x'),
    ] {
        assert_eq!(alarm_key(&mut state, press(code)), Ok(false), "{code:?}");
        labels.push(state.display_in_timezone("UTC"));
    }
    let prompt = |label: &str| format!("Add: {label} (j/k choose · Enter select · Esc cancel)");
    assert_eq!(
        labels,
        [
            prompt("Custom"),
            prompt("1 day before"),
            prompt("2 hours before"),
            prompt("1 day before"),
            prompt("Custom"),
            prompt("Custom"),
        ]
    );
    alarm_key(&mut state, key('k')).unwrap();
    assert_eq!(alarm_key(&mut state, press(KeyCode::Enter)), Ok(true));
    let data = editable_data(&state);
    assert_eq!(
        data.alarms,
        [
            EditableAlarm::Relative {
                relative_seconds: -900
            },
            EditableAlarm::Relative {
                relative_seconds: -86_400
            }
        ]
    );
    assert_eq!(data.selected, 1);
    assert_eq!(data.interaction, AlarmInteraction::Browse);
}

#[test]
fn the_custom_input_ignores_control_keys_and_reports_each_text_change() {
    let mut state = AlarmEditorState::from_existing(&[]);
    alarm_key(&mut state, key('a')).unwrap();
    alarm_key(&mut state, key('k')).unwrap();
    assert_eq!(alarm_key(&mut state, press(KeyCode::Enter)), Ok(false));
    assert_eq!(alarm_key(&mut state, press(KeyCode::Backspace)), Ok(false));
    assert_eq!(alarm_key(&mut state, key('2')), Ok(true));
    assert_eq!(alarm_key(&mut state, key('m')), Ok(true));
    assert_eq!(alarm_key(&mut state, press(KeyCode::Backspace)), Ok(true));
    assert_eq!(
        alarm_key(
            &mut state,
            KeyEvent::new(KeyCode::Char('h'), KeyModifiers::CONTROL)
        ),
        Ok(false)
    );
    assert_eq!(alarm_key(&mut state, press(KeyCode::Tab)), Ok(false));
    assert_eq!(alarm_key(&mut state, key('h')), Ok(true));
    assert_eq!(
        state.display_in_timezone("UTC"),
        "Custom: 2h (5m, 2h, 1d · Enter add · Esc cancel)"
    );
    assert_eq!(alarm_key(&mut state, press(KeyCode::Enter)), Ok(true));
    assert_eq!(state.display_in_timezone("UTC"), "> 2h before");
}

#[test]
fn an_invalid_edit_keeps_the_input_and_the_alarm() {
    let mut state = AlarmEditorState::from_existing(&[relative_alarm(-900)]);
    alarm_key(&mut state, press(KeyCode::Enter)).unwrap();
    assert_eq!(
        state.display_in_timezone("UTC"),
        "Edit: 15m (5m, 2h, 1d · Enter save · Esc cancel)"
    );
    type_text(&mut state, ", 1h", "UTC");
    assert_eq!(
        alarm_key(&mut state, press(KeyCode::Enter)),
        Err("Custom alarm must be one relative duration such as 5m, 2h, or 1d".into())
    );
    assert_eq!(
        state.display_in_timezone("UTC"),
        "Edit: 15m, 1h (5m, 2h, 1d · Enter save · Esc cancel)"
    );
    assert_eq!(
        editable_data(&state).alarms,
        [EditableAlarm::Relative {
            relative_seconds: -900
        }]
    );
}

#[test]
fn enter_on_an_absolute_alarm_edits_its_date_and_time_in_the_event_zone() {
    let mut state = absolute_edit_in_berlin();
    assert_eq!(
        state.display_in_timezone("Europe/Berlin"),
        "Absolute date: 2026-09-01 14:00 (Tab field · Enter save · Esc cancel)"
    );
    assert_eq!(
        state.handle_key(press(KeyCode::Tab), "Europe/Berlin"),
        Some(Ok(false))
    );
    assert_eq!(
        state.display_in_timezone("Europe/Berlin"),
        "Absolute time: 2026-09-01 14:00 (Tab field · Enter save · Esc cancel)"
    );
    type_text(&mut state, "\x7f\x7f30", "Europe/Berlin");
    state.handle_key(press(KeyCode::Tab), "Europe/Berlin");
    type_text(&mut state, "\x7f2", "Europe/Berlin");
    assert_eq!(
        state.handle_key(
            KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL),
            "Europe/Berlin"
        ),
        Some(Ok(false))
    );
    assert_eq!(
        state.handle_key(press(KeyCode::Left), "Europe/Berlin"),
        Some(Ok(false))
    );
    assert_eq!(
        state.display_in_timezone("Europe/Berlin"),
        "Absolute date: 2026-09-02 14:30 (Tab field · Enter save · Esc cancel)"
    );
    assert_eq!(
        state.handle_key(press(KeyCode::Enter), "Europe/Berlin"),
        Some(Ok(true))
    );
    let data = editable_data(&state);
    assert_eq!(
        data.alarms,
        [EditableAlarm::Absolute {
            date_time: Utc.with_ymd_and_hms(2026, 9, 2, 12, 30, 0).unwrap()
        }]
    );
    assert_eq!(data.interaction, AlarmInteraction::Browse);
}

#[test]
fn backspace_in_the_absolute_input_reports_only_a_removed_character() {
    let mut state = absolute_edit_in_berlin();
    state.handle_key(press(KeyCode::Tab), "Europe/Berlin");
    let results = (0..6)
        .map(|_| {
            state
                .handle_key(press(KeyCode::Backspace), "Europe/Berlin")
                .unwrap()
                .unwrap()
        })
        .collect::<Vec<_>>();
    assert_eq!(results, [true, true, true, true, true, false]);
    assert_eq!(
        state.display_in_timezone("Europe/Berlin"),
        "Absolute time: 2026-09-01  (Tab field · Enter save · Esc cancel)"
    );
}

#[test]
fn an_invalid_absolute_input_names_the_field_and_keeps_the_step() {
    let mut state = absolute_edit_in_berlin();
    type_text(&mut state, "\x7f\x7f", "Europe/Berlin");
    assert_eq!(
        state.handle_key(press(KeyCode::Enter), "Europe/Berlin"),
        Some(Err("Date must use YYYY-MM-DD".into()))
    );
    type_text(&mut state, "01", "Europe/Berlin");
    state.handle_key(press(KeyCode::Tab), "Europe/Berlin");
    type_text(&mut state, "\x7f\x7f\x7f", "Europe/Berlin");
    assert_eq!(
        state.handle_key(press(KeyCode::Enter), "Europe/Berlin"),
        Some(Err("Time must use HH:MM".into()))
    );
    // On 29 March 2026, the clocks in Berlin skip from 02:00 to 03:00.
    state.handle_key(press(KeyCode::Tab), "Europe/Berlin");
    type_text(&mut state, "\x7f\x7f\x7f\x7f\x7f03-29", "Europe/Berlin");
    state.handle_key(press(KeyCode::Tab), "Europe/Berlin");
    type_text(&mut state, "\x7f\x7f02:30", "Europe/Berlin");
    assert_eq!(
        state.handle_key(press(KeyCode::Enter), "Europe/Berlin"),
        Some(Err("This local time does not exist".into()))
    );
    assert_eq!(
        state.display_in_timezone("Europe/Berlin"),
        "Absolute time: 2026-03-29 02:30 (Tab field · Enter save · Esc cancel)"
    );
}

#[test]
fn an_absolute_alarm_in_an_invalid_zone_does_not_open_the_input() {
    let mut state = AlarmEditorState::from_existing(&[Alarm {
        relative_seconds: None,
        absolute_date: Some(Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap()),
        is_editable: true,
    }]);
    assert_eq!(
        state.handle_key(press(KeyCode::Enter), "Not/A_Zone"),
        Some(Err("Event time zone is invalid".into()))
    );
    assert_eq!(editable_data(&state).interaction, AlarmInteraction::Browse);
    assert_eq!(
        state.display_in_timezone("Not/A_Zone"),
        "> 1 Sep 2026, 12:00 UTC (absolute)"
    );
}

/// Types 02:30 on 25 October 2026 in Berlin. The clocks go back at 03:00, so that time occurs
/// twice: at 00:30 and at 01:30 UTC.
fn ambiguous_absolute_in_berlin() -> AlarmEditorState {
    let mut state = absolute_edit_in_berlin();
    type_text(&mut state, "\x7f\x7f\x7f\x7f\x7f10-25", "Europe/Berlin");
    state.handle_key(press(KeyCode::Tab), "Europe/Berlin");
    type_text(&mut state, "\x7f\x7f\x7f\x7f\x7f02:30", "Europe/Berlin");
    assert_eq!(
        state.handle_key(press(KeyCode::Enter), "Europe/Berlin"),
        Some(Ok(false))
    );
    state
}

#[test]
fn an_ambiguous_absolute_time_takes_the_instant_that_the_user_picks() {
    let first = Utc.with_ymd_and_hms(2026, 10, 25, 0, 30, 0).unwrap();
    let second = Utc.with_ymd_and_hms(2026, 10, 25, 1, 30, 0).unwrap();
    for (choice, expected) in [('1', first), ('2', second)] {
        let mut state = ambiguous_absolute_in_berlin();
        assert_eq!(
            editable_data(&state).interaction,
            AlarmInteraction::AbsoluteAmbiguous { first, second }
        );
        assert_eq!(state.handle_key(key('3'), "Europe/Berlin"), Some(Ok(false)));
        assert_eq!(
            state.handle_key(key(choice), "Europe/Berlin"),
            Some(Ok(true))
        );
        let data = editable_data(&state);
        assert_eq!(
            data.alarms,
            [EditableAlarm::Absolute {
                date_time: expected
            }]
        );
        assert_eq!(data.interaction, AlarmInteraction::Browse);
    }
    let mut state = ambiguous_absolute_in_berlin();
    assert_eq!(
        state.handle_key(press(KeyCode::Esc), "Europe/Berlin"),
        Some(Ok(false))
    );
    assert_eq!(
        editable_data(&state).alarms,
        [EditableAlarm::Absolute {
            date_time: Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap()
        }]
    );
}

#[test]
#[ignore = "bug: the ambiguous prompt formats the UTC instants, so both choices show +0000"]
fn the_ambiguous_prompt_shows_the_two_offsets_of_the_event_zone() {
    let state = ambiguous_absolute_in_berlin();
    assert_eq!(
        state.display_in_timezone("Europe/Berlin"),
        "Ambiguous local time: 1 +0200 · 2 +0100 · Esc cancel"
    );
}

#[test]
fn a_protected_alarm_list_leaves_every_key_to_the_form() {
    let mut state = AlarmEditorState::from_existing(&[relative_alarm(-630)]);
    for code in [KeyCode::Char('a'), KeyCode::Char('d'), KeyCode::Enter] {
        assert_eq!(state.handle_key(press(code), "UTC"), None, "{code:?}");
    }
    assert_eq!(state.display_in_timezone("UTC"), "Custom / protected alarm");
    assert_eq!(
        state.draft_alarms_and_mutation(false),
        Err("Custom / protected alarms cannot be duplicated".into())
    );
}

#[test]
fn a_save_during_an_open_step_or_with_a_later_offset_is_refused() {
    let mut state = AlarmEditorState::from_existing(&[relative_alarm(-900)]);
    alarm_key(&mut state, key('a')).unwrap();
    assert_eq!(
        state.draft_alarms_and_mutation(true),
        Err("Finish or cancel alarm editing before saving".into())
    );
    let AlarmEditorState::EditableBasic { data } = &mut state else {
        panic!("a basic alarm is editable");
    };
    data.interaction = AlarmInteraction::Browse;
    data.alarms = vec![EditableAlarm::Relative {
        relative_seconds: 60,
    }];
    assert_eq!(
        state.draft_alarms_and_mutation(true),
        Err("Relative alarms must be at or before the event".into())
    );
}

#[test]
fn only_a_list_of_absolute_alarms_allows_the_all_day_actions() {
    let absolute = Alarm {
        relative_seconds: None,
        absolute_date: Some(Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap()),
        is_editable: true,
    };
    let allows =
        |alarms: &[Alarm]| AlarmEditorState::from_existing(alarms).allows_all_day_actions();
    assert!(allows(std::slice::from_ref(&absolute)));
    assert!(!allows(&[absolute.clone(), relative_alarm(-900)]));
    assert!(!allows(&[relative_alarm(-900)]));
    assert!(!allows(&[]));
    let mut emptied = AlarmEditorState::from_existing(&[absolute]);
    alarm_key(&mut emptied, key('d')).unwrap();
    assert!(!emptied.allows_all_day_actions());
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
