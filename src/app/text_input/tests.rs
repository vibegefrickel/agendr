use super::*;
use crate::app::{
    CalendarForm, CalendarTextForm, Mode,
    test_support::{app_on_fixed_day, app_with_mock_events, key, status_text},
};
use std::os::unix::process::ExitStatusExt as _;

/// Gives a key with `modifiers`.
fn with(code: KeyCode, modifiers: KeyModifiers) -> KeyEvent {
    KeyEvent::new(code, modifiers)
}

/// Gives a key without a modifier.
fn plain(code: KeyCode) -> KeyEvent {
    with(code, KeyModifiers::NONE)
}

/// Gives a key with Ctrl.
fn control(character: char) -> KeyEvent {
    with(KeyCode::Char(character), KeyModifiers::CONTROL)
}

/// Gives a key with Alt.
fn alt(code: KeyCode) -> KeyEvent {
    with(code, KeyModifiers::ALT)
}

/// Gives a field with `text` and the cursor at character `cursor`.
fn field_at(text: &str, cursor: usize) -> TextField {
    let mut field = TextField::from(text);
    field.move_start();
    for _ in 0..cursor {
        field.move_right();
    }
    field
}

/// Applies `key` to a field and gives the text and the cursor after it.
fn after(key: KeyEvent, text: &str, cursor: usize) -> (String, usize) {
    let mut field = field_at(text, cursor);
    assert!(edit_for_key(&key, &mut field).is_some(), "{key:?}");
    (field.text().to_owned(), field.cursor())
}

#[test]
fn a_character_without_ctrl_or_alt_goes_in_at_the_cursor() {
    assert_eq!(after(key('x'), "ab", 1), ("axb".into(), 2));
    assert_eq!(
        after(with(KeyCode::Char('X'), KeyModifiers::SHIFT), "ab", 2),
        ("abX".into(), 3)
    );
    assert_eq!(after(key('ü'), "", 0), ("ü".into(), 1));
}

#[test]
fn the_arrow_keys_move_one_character() {
    assert_eq!(after(plain(KeyCode::Left), "abc", 2), ("abc".into(), 1));
    assert_eq!(after(plain(KeyCode::Right), "abc", 2), ("abc".into(), 3));
}

#[test]
fn alt_with_an_arrow_or_b_and_f_moves_one_word() {
    let text = "one two three";
    for word_left in [alt(KeyCode::Left), alt(KeyCode::Char('b'))] {
        assert_eq!(after(word_left, text, 9), (text.into(), 8));
    }
    for word_right in [alt(KeyCode::Right), alt(KeyCode::Char('f'))] {
        assert_eq!(after(word_right, text, 4), (text.into(), 7));
    }
}

#[test]
fn home_end_ctrl_a_and_ctrl_e_go_to_the_ends() {
    for start in [plain(KeyCode::Home), control('a')] {
        assert_eq!(after(start, "abc", 2), ("abc".into(), 0));
    }
    for end in [plain(KeyCode::End), control('e')] {
        assert_eq!(after(end, "abc", 1), ("abc".into(), 3));
    }
}

#[test]
fn backspace_and_ctrl_h_delete_before_the_cursor() {
    for delete in [plain(KeyCode::Backspace), control('h')] {
        assert_eq!(after(delete, "abc", 2), ("ac".into(), 1));
    }
}

#[test]
fn delete_and_ctrl_d_delete_under_the_cursor() {
    for delete in [plain(KeyCode::Delete), control('d')] {
        assert_eq!(after(delete, "abc", 1), ("ac".into(), 1));
    }
}

#[test]
fn ctrl_w_u_and_k_delete_a_word_the_start_and_the_end() {
    assert_eq!(
        after(control('w'), "one two three", 8),
        ("one three".into(), 4)
    );
    assert_eq!(after(control('u'), "one two", 4), ("two".into(), 0));
    assert_eq!(after(control('k'), "one two", 3), ("one".into(), 3));
}

#[test]
fn a_key_outside_the_map_is_no_text_edit() {
    let mut field = field_at("abc", 1);
    for other in [
        plain(KeyCode::Enter),
        plain(KeyCode::Esc),
        plain(KeyCode::Tab),
        plain(KeyCode::Up),
        plain(KeyCode::Down),
        control('x'),
        control('g'),
        alt(KeyCode::Char('x')),
        with(
            KeyCode::Char('a'),
            KeyModifiers::CONTROL | KeyModifiers::ALT,
        ),
        with(KeyCode::Left, KeyModifiers::CONTROL),
    ] {
        assert_eq!(edit_for_key(&other, &mut field), None, "{other:?}");
    }
    assert_eq!((field.text(), field.cursor()), ("abc", 1));
}

#[test]
fn an_edit_reports_only_a_changed_text() {
    let mut field = field_at("abc", 0);
    assert_eq!(edit_for_key(&plain(KeyCode::Left), &mut field), Some(false));
    assert_eq!(
        edit_for_key(&plain(KeyCode::Right), &mut field),
        Some(false)
    );
    assert_eq!(field.cursor(), 1);
    assert_eq!(edit_for_key(&control('u'), &mut field), Some(true));
    assert_eq!(field.text(), "bc");
}

#[test]
fn only_ctrl_g_is_the_editor_key() {
    assert!(is_editor_key(&control('g')));
    assert!(!is_editor_key(&key('g')));
    assert!(!is_editor_key(&alt(KeyCode::Char('g'))));
    assert!(!is_editor_key(&with(
        KeyCode::Char('g'),
        KeyModifiers::CONTROL | KeyModifiers::ALT
    )));
}

/// Types `text`, moves two characters to the left, deletes one and types `X`. The old code
/// only pushed and popped at the end, so it gave `text` without its last character plus `X`.
fn edit_in_the_middle(app: &mut App, text: &str) {
    for character in text.chars() {
        app.handle_key(key(character));
    }
    app.handle_key(plain(KeyCode::Left));
    app.handle_key(plain(KeyCode::Left));
    app.handle_key(plain(KeyCode::Backspace));
    app.handle_key(key('X'));
}

/// Gives the text of the focused field of the top overlay.
fn focused_text(app: &mut App) -> String {
    app.modal_mut()
        .and_then(focused_text_field)
        .map(|field| field.text().to_owned())
        .unwrap_or_default()
}

#[tokio::test]
async fn the_insert_line_edits_in_the_middle_of_its_text() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key('i'));
    assert_eq!(app.mode(), Mode::InsertLine);
    edit_in_the_middle(&mut app, "Lunch");
    assert_eq!(app.input_line(), Some("LuXch"));
}

#[tokio::test]
async fn ctrl_e_in_the_insert_line_moves_the_cursor_to_the_end() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key('i'));
    for character in "10:00 Lunch".chars() {
        app.handle_key(key(character));
    }
    app.handle_key(control('a'));
    app.handle_key(control('e'));
    app.handle_key(key('!'));
    assert_eq!(app.mode(), Mode::InsertLine);
    assert_eq!(app.input_line(), Some("10:00 Lunch!"));
}

#[tokio::test]
async fn the_date_jump_edits_in_the_middle_of_its_text() {
    let mut app = app_on_fixed_day().await;
    app.execute_action(crate::app::UserAction::OpenDateJump);
    edit_in_the_middle(&mut app, "today");
    assert_eq!(app.input_line(), Some("toXay"));
}

#[tokio::test]
async fn the_search_edits_in_the_middle_and_refreshes_only_on_a_text_change() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key('/'));
    edit_in_the_middle(&mut app, "fixture");
    assert_eq!(app.query_list().unwrap().query.text(), "fixtXre");
    app.query_list_mut().unwrap().selected = 1;
    app.handle_key(plain(KeyCode::Left));
    assert_eq!(app.query_list().unwrap().selected, 1);
    app.handle_key(control('u'));
    assert_eq!(app.query_list().unwrap().query.text(), "Xre");
    assert_eq!(app.query_list().unwrap().selected, 0);
}

#[tokio::test]
async fn the_palette_edits_in_the_middle_of_its_query() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key(':'));
    edit_in_the_middle(&mut app, "view");
    assert_eq!(app.query_list().unwrap().query.text(), "vXew");
}

/// Moves the focus of the open event form to `field`.
fn focus(app: &mut App, field: FormField) {
    for _ in 0..30 {
        if app.event_form().is_some_and(|form| form.field() == field) {
            return;
        }
        app.handle_key(plain(KeyCode::Tab));
    }
    panic!("the form has no field {field:?}");
}

#[tokio::test]
async fn a_text_field_of_the_event_form_edits_in_the_middle() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    focus(&mut app, FormField::Location);
    edit_in_the_middle(&mut app, "Berlin");
    assert_eq!(app.event_form().unwrap().location.text(), "BerXin");
    assert!(app.event_form().unwrap().dirty);
}

#[tokio::test]
async fn a_cursor_move_in_the_event_form_does_not_mark_it_as_changed() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    focus(&mut app, FormField::Start);
    app.handle_key(plain(KeyCode::Left));
    app.handle_key(plain(KeyCode::Home));
    let form = app.event_form().unwrap();
    assert_eq!(form.start.cursor(), 0);
    assert!(!form.dirty);
}

#[tokio::test]
async fn the_arrow_keys_still_change_a_choice_row_of_the_event_form() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    focus(&mut app, FormField::AllDay);
    app.handle_key(plain(KeyCode::Right));
    assert!(app.event_form().unwrap().all_day);
}

#[tokio::test]
async fn the_recurrence_end_date_edits_in_the_middle_and_checks_the_date() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    focus(&mut app, FormField::Recurrence);
    app.handle_key(plain(KeyCode::Right));
    focus(&mut app, FormField::RecurrenceEnds);
    app.handle_key(plain(KeyCode::Right));
    focus(&mut app, FormField::RecurrenceEndDate);
    edit_in_the_middle(&mut app, "2030-01-319");
    let crate::app::RecurrenceEditorState::Structured(data) = &app.event_form().unwrap().recurrence
    else {
        panic!("the form has no structured rule");
    };
    assert_eq!(data.end_date_buffer.text(), "2030-01-X19");
    assert_eq!(data.validated_end_date, None);
}

#[tokio::test]
async fn the_custom_alarm_input_edits_in_the_middle() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    focus(&mut app, FormField::Alarms);
    app.handle_key(key('a'));
    // The last preset row opens the custom input.
    app.handle_key(key('k'));
    app.handle_key(plain(KeyCode::Enter));
    edit_in_the_middle(&mut app, "15m");
    let form = app.event_form().unwrap();
    assert_eq!(form.alarm_state.text_input().unwrap().field.text(), "X5m");
    assert!(form.dirty);
}

#[tokio::test]
async fn the_calendar_create_form_edits_in_the_middle_of_its_text_rows() {
    let mut app = app_on_fixed_day().await;
    app.enter_modal(Modal::CalendarCreate(CalendarForm::new()));
    edit_in_the_middle(&mut app, "Work");
    assert_eq!(app.calendar_form_mut().unwrap().title.text(), "WXrk");
    app.handle_key(plain(KeyCode::Tab));
    app.handle_key(plain(KeyCode::Left));
    app.handle_key(plain(KeyCode::Backspace));
    assert_eq!(app.calendar_form_mut().unwrap().color.text(), "#5E9EF");
    assert!(app.calendar_form_mut().unwrap().source_index.is_none());
}

#[tokio::test]
async fn the_calendar_rename_form_edits_in_the_middle() {
    let mut app = app_on_fixed_day().await;
    let calendar = app.snapshot.calendars[0].clone();
    app.enter_modal(Modal::CalendarEdit(CalendarTextForm::new(
        &calendar,
        crate::app::CalendarAttribute::Title,
    )));
    app.handle_key(control('u'));
    edit_in_the_middle(&mut app, "Home");
    assert_eq!(app.calendar_text_form_mut().unwrap().value.text(), "HXme");
}

#[tokio::test]
async fn ctrl_g_asks_for_the_editor_with_the_text_of_the_focused_field() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key('i'));
    for character in "Lunch".chars() {
        app.handle_key(key(character));
    }
    assert!(app.handle_key(control('g')).is_none());
    assert_eq!(
        app.take_editor_request(),
        Some(EditorRequest {
            text: "Lunch".into(),
            multi_line: false,
        })
    );
    assert_eq!(app.take_editor_request(), None);
    assert_eq!(app.input_line(), Some("Lunch"));
}

#[tokio::test]
async fn only_the_notes_of_the_event_form_keep_their_lines() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    for (field, multi_line) in [
        (FormField::Title, false),
        (FormField::Notes, true),
        (FormField::Url, false),
    ] {
        focus(&mut app, field);
        app.handle_key(control('g'));
        assert_eq!(
            app.take_editor_request().map(|request| request.multi_line),
            Some(multi_line),
            "{field:?}"
        );
    }
}

#[tokio::test]
async fn ctrl_g_in_a_choice_row_or_without_a_field_asks_for_nothing() {
    let (mut app, _) = app_with_mock_events().await;
    app.handle_key(control('g'));
    assert_eq!(app.take_editor_request(), None);
    app.begin_new_form();
    focus(&mut app, FormField::AllDay);
    app.handle_key(control('g'));
    assert_eq!(app.take_editor_request(), None);
}

#[tokio::test]
async fn ctrl_g_in_the_custom_alarm_input_asks_for_its_text() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    focus(&mut app, FormField::Alarms);
    app.handle_key(key('a'));
    app.handle_key(key('k'));
    app.handle_key(plain(KeyCode::Enter));
    app.handle_key(key('5'));
    app.handle_key(control('g'));
    assert_eq!(
        app.take_editor_request().map(|request| request.text),
        Some("5".into())
    );
}

#[tokio::test]
async fn the_editor_text_replaces_the_field_with_the_cursor_at_the_end() {
    let (mut app, _) = app_with_mock_events().await;
    app.begin_new_form();
    focus(&mut app, FormField::Notes);
    app.handle_key(key('a'));
    app.handle_key(plain(KeyCode::Home));
    app.apply_editor_result(Ok("first line\nsecond line".into()));
    let form = app.event_form().unwrap();
    assert_eq!(form.notes.text(), "first line\nsecond line");
    assert_eq!(
        form.notes.cursor(),
        "first line\nsecond line".chars().count()
    );
    assert!(form.dirty);
    assert_eq!(focused_text(&mut app), "first line\nsecond line");
}

#[tokio::test]
async fn the_editor_text_refreshes_the_search_results() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key('/'));
    app.apply_editor_result(Ok("zzz-no-match".into()));
    assert_eq!(app.query_list().unwrap().query.text(), "zzz-no-match");
    assert!(app.search_results().is_empty());
}

#[tokio::test]
async fn a_failed_edit_writes_the_status_line_and_keeps_the_text() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key('i'));
    app.handle_key(key('x'));
    app.apply_editor_result(Err(EditorError::NoEditor));
    assert_eq!(
        status_text(&app),
        Some("No editor found: set $VISUAL or $EDITOR, or install nvim")
    );
    assert_eq!(app.input_line(), Some("x"));
    app.apply_editor_result(Err(EditorError::Failed(
        std::process::ExitStatus::from_raw(256),
    )));
    assert_eq!(
        status_text(&app),
        Some("The editor exited with exit status: 1")
    );
    assert_eq!(app.input_line(), Some("x"));
}

#[tokio::test]
async fn the_viewport_width_keeps_the_cursor_of_the_focused_field_in_view() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key('i'));
    for character in "abcdefghij".chars() {
        app.handle_key(key(character));
    }
    app.scroll_text_into_view(5);
    let Some(Modal::InsertLine(field)) = app.modal() else {
        panic!("the insert line is not open");
    };
    assert_eq!(field.visible(5), ("ghij".into(), 4));
}
