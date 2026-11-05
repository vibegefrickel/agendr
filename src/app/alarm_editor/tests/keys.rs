use super::*;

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
