use super::*;
use crate::app::{
    palette::PaletteCommand,
    test_support::{snapshot_event_mut, status_text},
};

/// Opens Architecture review with `url` and `location` in a calendar without write permission.
async fn read_only_review(url: &str, location: &str) -> App {
    let mut app = app_on_fixed_day().await;
    let event = snapshot_event_mut(&mut app, "mock-review");
    event.url = url.into();
    event.location = location.into();
    let calendar_id = event.calendar_id.clone();
    for calendar in &mut app.snapshot.calendars {
        if calendar.id == calendar_id {
            calendar.is_writable = false;
        }
    }
    assert!(app.select_visible_event_id("mock-review"));
    press(&mut app, KeyCode::Enter);
    app
}

/// Gives the title of the calendar of Architecture review.
fn review_calendar_title(app: &App) -> String {
    let event = crate::app::test_support::snapshot_event(app, "mock-review");
    app.calendar(&event.calendar_id).unwrap().title.clone()
}

#[tokio::test]
async fn a_read_only_event_opens_the_editor_read_only_and_names_the_calendar() {
    let app = read_only_review("", "").await;
    assert_eq!(app.mode(), Mode::View);
    let form = open_form(&app);
    assert!(form.is_read_only());
    assert_eq!(
        form.editor_mode,
        EditorMode::Edit {
            event_id: "mock-review".into()
        }
    );
    let expected = format!("Calendar “{}” is read-only", review_calendar_title(&app));
    assert_eq!(status_text(&app), Some(expected.as_str()));
}

#[tokio::test]
async fn a_writable_event_opens_the_editor_that_takes_changes() {
    let mut app = app_on_fixed_day().await;
    assert!(app.select_visible_event_id("mock-review"));
    press(&mut app, KeyCode::Enter);
    assert!(!open_form(&app).is_read_only());
    assert_eq!(status_text(&app), None);
}

#[tokio::test]
async fn no_key_changes_a_value_of_the_read_only_editor() {
    let mut app = read_only_review("https://example.com", "Berlin").await;
    let before = open_form(&app).clone();
    let keys = [
        key('x'),
        key(' '),
        KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Delete, KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Left, KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Right, KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL),
        KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL),
    ];
    // The Title row is a text field, the Calendar and the All day rows are choices.
    for field in [FormField::Title, FormField::Calendar, FormField::AllDay] {
        select_form_field(&mut app, field);
        for pressed in keys {
            assert!(app.handle_key(pressed).is_none(), "{field:?} {pressed:?}");
        }
    }
    let after = open_form(&app);
    assert_eq!(after.title.text(), before.title.text());
    assert_eq!(after.calendar_index, before.calendar_index);
    assert_eq!(after.all_day, before.all_day);
    assert!(!after.dirty);
    assert!(
        app.take_editor_request().is_none(),
        "Ctrl-G opens no editor"
    );
    assert_eq!(app.mode(), Mode::View);
}

#[tokio::test]
async fn ctrl_s_in_the_read_only_editor_sends_nothing() {
    let mut app = read_only_review("", "").await;
    let save = KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL);
    assert!(app.handle_key(save).is_none());
    assert_eq!(app.mutation_state, MutationState::Idle);
    assert_eq!(app.mode(), Mode::View);
}

/// Gives the row offset of the open read-only form.
fn view_scroll(app: &App) -> u16 {
    match open_form(app).access {
        FormAccess::ReadOnly { scroll } => scroll,
        FormAccess::Editable => panic!("the form must be read-only"),
    }
}

#[tokio::test]
async fn the_navigation_keys_scroll_the_read_only_editor_up_to_its_limit() {
    let mut app = read_only_review("", "").await;
    app.limit_form_scroll(10);
    let steps = [
        (KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), 1),
        (key('j'), 2),
        (KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), 3),
        (key('k'), 2),
        (KeyEvent::new(KeyCode::Up, KeyModifiers::NONE), 1),
        (KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT), 0),
        (KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE), 8),
        (KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE), 10),
        (KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE), 2),
    ];
    for (pressed, scroll) in steps {
        assert!(app.handle_key(pressed).is_none(), "{pressed:?}");
        assert_eq!(view_scroll(&app), scroll, "{pressed:?}");
    }
    // A smaller limit, for example after a resize, pulls the offset back at once.
    app.limit_form_scroll(1);
    assert_eq!(view_scroll(&app), 1);
    // The editable form has no row offset, so a limit changes nothing there.
    let mut writable = app_on_fixed_day().await;
    assert!(writable.select_visible_event_id("mock-review"));
    press(&mut writable, KeyCode::Enter);
    writable.limit_form_scroll(0);
    press(&mut writable, KeyCode::Down);
    assert_eq!(open_form(&writable).access, FormAccess::Editable);
}

#[tokio::test]
async fn esc_closes_the_read_only_editor_without_a_question_and_help_returns_to_it() {
    let mut app = read_only_review("", "").await;
    app.handle_key(key('?'));
    assert_eq!(app.mode(), Mode::Help);
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.mode(), Mode::View);
    // A dirty flag never comes from a key here. The question still never asks.
    app.event_form_mut().unwrap().dirty = true;
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some("mock-review")
    );
}

#[tokio::test]
async fn o_in_the_read_only_editor_opens_the_url_or_the_location() {
    // The Title row is selected. In the read-only editor, `o` types no letter.
    let mut app = read_only_review("https://example.com", "Berlin Mitte").await;
    assert_eq!(open_form(&app).field(), FormField::Title);
    assert!(matches!(
        app.handle_key(key('o')),
        Some(AppCommand::Worker(WorkerCommand::OpenUrl(url))) if url == "https://example.com"
    ));

    let mut app = read_only_review("", "Berlin Mitte").await;
    assert!(matches!(
        app.handle_key(key('o')),
        Some(AppCommand::Worker(WorkerCommand::OpenUrl(url)))
            if url == "https://maps.apple.com/?q=Berlin%20Mitte"
    ));

    let mut app = read_only_review("", "").await;
    assert!(app.handle_key(key('o')).is_none());
    assert_eq!(
        status_text(&app),
        Some("This event has no URL or location to open")
    );
}

#[tokio::test]
async fn the_palette_edit_opens_the_read_only_editor() {
    let mut app = read_only_review("", "").await;
    press(&mut app, KeyCode::Esc);
    let edit = app
        .palette_entries_for("")
        .into_iter()
        .find(|entry| entry.command == PaletteCommand::EditEvent)
        .unwrap();
    assert!(edit.enabled());
    app.execute_palette(PaletteCommand::EditEvent);
    assert!(open_form(&app).is_read_only());
}

#[tokio::test]
async fn the_editor_keeps_the_people_of_an_edit_and_drops_them_in_a_duplicate() {
    let mut app = app_on_fixed_day().await;
    let event = snapshot_event_mut(&mut app, "mock-review");
    event.organizer = Some(Attendee {
        name: "Ada".into(),
        ..Attendee::default()
    });
    event.attendees = vec![Attendee::default(); 2];
    let event = event.clone();
    let edit = EventForm::from_event(&event, &app.snapshot.calendars, &app.clock);
    assert_eq!(edit.organizer, event.organizer);
    assert_eq!(edit.attendees.len(), 2);
    let duplicate = EventForm::duplicate_from(&event, &app.snapshot.calendars, &app.clock);
    assert_eq!(duplicate.organizer, None);
    assert!(duplicate.attendees.is_empty());
}

#[test]
fn encode_url_component_percent_encodes_special_characters() {
    use super::handlers::encode_url_component;
    assert_eq!(encode_url_component("Az09-_.~"), "Az09-_.~");
    assert_eq!(encode_url_component("New York"), "New%20York");
    assert_eq!(encode_url_component("a/b?c&d"), "a%2Fb%3Fc%26d");
    assert_eq!(encode_url_component("über"), "%C3%BCber");
}
