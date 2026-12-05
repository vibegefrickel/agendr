use super::*;
use crossterm::event::KeyEventKind;

fn press_key(app: &mut App, code: KeyCode, modifiers: KeyModifiers) {
    app.handle_key(KeyEvent::new(code, modifiers));
}

fn press_char(app: &mut App, pressed: char) {
    press_key(app, KeyCode::Char(pressed), KeyModifiers::NONE);
}

/// Opens the editor of a one-time event, changes it and presses Esc: the discard question
/// stands over the editor.
async fn discard_app() -> App {
    let (mut app, _) = app_with_mock_events().await;
    app.selected_event = app
        .snapshot
        .events
        .iter()
        .position(|event| event.id == "mock-review")
        .unwrap();
    app.handle_key(key('e'));
    assert_eq!(app.mode(), Mode::Form);
    app.event_form_mut().unwrap().dirty = true;
    press_key(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(app.mode(), Mode::DiscardConfirm);
    app
}

fn delete_app() -> App {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.enter_modal(Modal::Delete(DeleteFlow {
        event_id: "missing".into(),
        recurrence_scope: None,
    }));
    app
}

fn scope_app() -> App {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.enter_modal(Modal::RecurringScope(RecurringMutation {
        event_id: "missing".into(),
        action: RecurrenceMutationAction::Delete { ask: true },
    }));
    app
}

/// Sends every key that must leave the question open, one after the other.
fn assert_stays(app: &mut App, mode: Mode) {
    let keys = [
        (KeyCode::Char('x'), KeyModifiers::NONE),
        (KeyCode::Enter, KeyModifiers::NONE),
        (KeyCode::Char('y'), KeyModifiers::CONTROL),
        (KeyCode::Char('1'), KeyModifiers::ALT),
    ];
    for (code, modifiers) in keys {
        press_key(app, code, modifiers);
        assert_eq!(app.mode(), mode, "{code:?} {modifiers:?}");
    }
    let mut release = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    release.kind = KeyEventKind::Release;
    app.handle_key(release);
    assert_eq!(app.mode(), mode, "a release of Esc");
}

#[tokio::test]
async fn the_discard_question_reads_save_discard_and_keep_editing() {
    let app = discard_app().await;
    let question = app.question().unwrap();
    let view = question.view();
    assert_eq!(view.text, "unsaved changes");
    assert_eq!(view.answers, &[('y', "save"), ('n', "discard")]);
    assert_eq!(view.cancel, "keep editing");
}

#[tokio::test]
async fn the_discard_question_keeps_the_editor_on_esc_and_ignores_other_keys() {
    let mut app = discard_app().await;
    assert_stays(&mut app, Mode::DiscardConfirm);
    press_key(&mut app, KeyCode::Esc, KeyModifiers::NONE);
    assert_eq!(app.mode(), Mode::Form);
    assert!(app.event_form().unwrap().dirty);
}

#[tokio::test]
async fn the_discard_question_closes_the_editor_on_n_and_capital_n() {
    for pressed in ['n', 'N'] {
        let mut app = discard_app().await;
        press_char(&mut app, pressed);
        assert_eq!(app.mode(), Mode::Normal, "{pressed}");
        assert!(app.event_form().is_none(), "{pressed}");
    }
}

#[tokio::test]
async fn the_discard_question_saves_on_y_and_capital_y() {
    for pressed in ['y', 'Y'] {
        let mut app = discard_app().await;
        let command = app.handle_key(key(pressed));
        assert!(command.is_some(), "{pressed} gives a save command");
    }
}

#[test]
fn the_delete_question_reads_delete_and_keep() {
    let question = delete_app().question().unwrap();
    let view = question.view();
    assert_eq!(view.text, "delete “event”");
    assert_eq!(view.answers, &[('y', "delete")]);
    assert_eq!(view.cancel, "keep");
}

#[test]
fn the_delete_question_answers_y_and_keeps_on_other_keys() {
    let mut app = delete_app();
    press_char(&mut app, 'y');
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Event no longer exists")
    );
    // Enter deleted before. It answers nothing now.
    let mut app = delete_app();
    assert_stays(&mut app, Mode::Delete);
}

#[test]
fn the_delete_question_maps_n_capital_n_q_and_esc_to_keep() {
    for code in [
        KeyCode::Char('n'),
        KeyCode::Char('N'),
        KeyCode::Char('q'),
        KeyCode::Esc,
    ] {
        let mut app = delete_app();
        press_key(&mut app, code, KeyModifiers::NONE);
        assert_eq!(app.mode(), Mode::Normal, "{code:?}");
        assert!(app.status().is_none(), "{code:?} deletes nothing");
    }
}

#[test]
fn the_scope_question_reads_both_scopes_and_cancel() {
    let question = scope_app().question().unwrap();
    let view = question.view();
    assert_eq!(view.text, "delete recurring event");
    assert_eq!(
        view.answers,
        &[('1', "this occurrence"), ('2', "this and future")]
    );
    assert_eq!(view.cancel, "cancel");
}

#[tokio::test]
async fn the_scope_question_answers_one_and_two() {
    for (pressed, span) in [('1', EventSpan::ThisEvent), ('2', EventSpan::FutureEvents)] {
        let (mut app, _) = app_with_mock_events().await;
        app.selected_event = app
            .snapshot
            .events
            .iter()
            .position(|event| event.id == "mock-standup")
            .unwrap();
        app.handle_key(key('x'));
        assert_eq!(app.mode(), Mode::RecurringDeleteScope);
        press_char(&mut app, pressed);
        assert_eq!(app.mode(), Mode::Delete);
        assert_eq!(app.delete_flow().unwrap().span(), span);
    }
}

#[test]
fn the_scope_question_maps_q_and_esc_to_cancel_and_keeps_on_other_keys() {
    for code in [KeyCode::Char('q'), KeyCode::Esc] {
        let mut app = scope_app();
        press_key(&mut app, code, KeyModifiers::NONE);
        assert_eq!(app.mode(), Mode::Normal, "{code:?}");
    }
    let mut app = scope_app();
    assert_stays(&mut app, Mode::RecurringDeleteScope);
}

#[test]
fn no_question_is_open_without_a_confirm_modal() {
    let app = App::new(Config::default(), Snapshot::default());
    assert!(app.question().is_none());
}
