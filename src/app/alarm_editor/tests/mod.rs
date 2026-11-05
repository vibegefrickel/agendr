use super::{
    text::{AbsoluteResolution, absolute_edit_buffers, resolve_absolute_alarm},
    *,
};
use crate::app::test_support::key;
use chrono::TimeZone;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

mod keys;
mod state;

fn alarm_key(state: &mut AlarmEditorState, key: KeyEvent) -> Result<bool, String> {
    state
        .handle_key(key, "UTC")
        .expect("alarm key should be handled")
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
