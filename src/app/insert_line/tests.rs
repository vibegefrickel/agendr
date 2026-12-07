use super::*;
use crate::app::{
    Mode, MutationEffect, UserAction, WorkerUpdate,
    recurrence_editor::{RecurrenceEditorState, RecurrenceEndMode, WeekdayCursor},
    test_support::{
        FIXED_DAY, app_on_fixed_day, app_with_mock_events, dispatch_session, event_mutation,
    },
};
use crate::model::{RecurrenceFrequency, RecurrenceRule};
use crate::test_time::berlin;
use jiff::{SignedDuration, Timestamp, civil::date, tz::TimeZone};
use std::collections::BTreeSet;

fn press(app: &mut App, code: KeyCode) -> Option<AppCommand> {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE))
}

fn control(app: &mut App, character: char) -> Option<AppCommand> {
    app.handle_key(KeyEvent::new(
        KeyCode::Char(character),
        KeyModifiers::CONTROL,
    ))
}

/// Opens the insert line on `FIXED_DAY` and types `input`, as the user does.
async fn typed(input: &str) -> App {
    let mut app = app_on_fixed_day().await;
    press(&mut app, KeyCode::Char('a'));
    for character in input.chars() {
        press(&mut app, KeyCode::Char(character));
    }
    app
}

/// Gives the created event of a handler result.
fn created(command: Option<AppCommand>) -> EventDraft {
    match event_mutation(command) {
        Some(EventMutation::Create { event }) => event,
        other => panic!("the insert line must create an event, not {other:?}"),
    }
}

fn berlin_local(instant: Timestamp) -> String {
    instant
        .to_zoned_datetime(berlin())
        .strftime("%F %H:%M")
        .to_string()
}

fn input_of(app: &App) -> Option<&str> {
    match app.modal() {
        Some(Modal::InsertLine(input)) => Some(input.text()),
        _ => None,
    }
}

#[tokio::test]
async fn i_opens_an_empty_insert_line() {
    let (mut app, _) = app_with_mock_events().await;
    app.mutation_state = MutationState::Saving;
    press(&mut app, KeyCode::Char('a'));
    assert_eq!(app.mode(), Mode::InsertLine);
    assert_eq!(input_of(&app), Some(""));
    assert_eq!(app.mutation_state, MutationState::Idle);
}

#[tokio::test]
async fn the_insert_line_edits_its_text_and_closes_on_escape() {
    let (mut app, _) = app_with_mock_events().await;
    app.execute_action(UserAction::InsertEvent);
    for character in "Lunch!".chars() {
        press(&mut app, KeyCode::Char(character));
    }
    press(&mut app, KeyCode::Backspace);
    assert_eq!(input_of(&app), Some("Lunch"));
    // A control letter without a text edit types nothing.
    assert!(control(&mut app, 'x').is_none());
    assert_eq!(input_of(&app), Some("Lunch"));
    press(&mut app, KeyCode::Esc);
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn control_e_moves_the_cursor_to_the_end_and_opens_nothing() {
    let mut app = typed("Lunch").await;
    control(&mut app, 'a');
    assert!(control(&mut app, 'e').is_none());
    assert_eq!(app.mode(), Mode::InsertLine);
    press(&mut app, KeyCode::Char('!'));
    assert_eq!(input_of(&app), Some("Lunch!"));
}

#[tokio::test]
async fn enter_with_a_ready_line_opens_the_editor_without_a_status() {
    let mut app = typed("14:00 Stand-up").await;
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert_eq!(app.mode(), Mode::Form);
    assert!(app.status().is_none());
}

#[tokio::test]
async fn the_parse_uses_on_the_active_date_in_the_zone_of_the_clock() {
    let app = typed("14:00 Stand-up").await;
    let draft = app.parse_insert_line().draft.unwrap();
    let EventTimeInput::Timed { start, end } = draft.time else {
        panic!("a timed draft");
    };
    assert_eq!(berlin_local(start), "2026-09-10 14:00");
    assert_eq!(berlin_local(end), "2026-09-10 15:00");
}

#[tokio::test]
async fn control_s_saves_a_ready_line_as_a_create_command() {
    let mut app = typed("14:00 Stand-up @ Room 3 in Kalender personal / Bring notes").await;
    let event = created(control(&mut app, 's'));
    assert_eq!(event.title, "Stand-up");
    assert_eq!(event.calendar_id, "personal");
    assert_eq!(event.location, "Room 3");
    assert_eq!(event.notes, "Bring notes");
    assert_eq!(event.time_zone, "Europe/Berlin");
    assert_eq!(event.availability, Availability::Busy);
    // A timed event gets the default alarm of the full editor: 15 minutes before the start.
    assert_eq!(
        event.alarms,
        [crate::model::Alarm {
            relative_seconds: Some(-15 * 60),
            absolute_date: None,
            is_editable: true,
        }]
    );
    assert!(event.recurrence.is_empty());
    assert_eq!(event.id, None);
    let EventTimeInput::Timed { start, end } = event.time else {
        panic!("a timed event");
    };
    assert_eq!(
        (berlin_local(start), berlin_local(end)),
        ("2026-09-10 14:00".into(), "2026-09-10 15:00".into())
    );
    assert_eq!(app.mutation_state, MutationState::Saving);
    assert_eq!(
        input_of(&app),
        Some("14:00 Stand-up @ Room 3 in Kalender personal / Bring notes")
    );
}

#[tokio::test]
async fn control_s_saves_an_all_day_line_on_the_active_date() {
    let mut app = typed("Geburtstag Anna").await;
    let event = created(control(&mut app, 's'));
    assert_eq!(event.title, "Geburtstag Anna");
    assert_eq!(event.calendar_id, "work");
    assert_eq!((event.location.as_str(), event.notes.as_str()), ("", ""));
    assert_eq!(
        event.time,
        EventTimeInput::AllDay {
            start_date: FIXED_DAY,
            end_date_exclusive: FIXED_DAY.tomorrow().unwrap(),
        }
    );
}

#[tokio::test]
async fn the_confirmed_save_closes_the_insert_line() {
    let mut app = typed("Lunch").await;
    let command = control(&mut app, 's').unwrap();
    let session = dispatch_session(&mut app, command);
    let start = FIXED_DAY
        .at(0, 0, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
        .timestamp();
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Created {
            event_id: "new".into(),
            interval: (start, start + SignedDuration::from_hours(24)),
        },
    });
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn control_s_with_an_incomplete_line_shows_its_first_warning_and_stays_open() {
    let mut app = typed("14:00").await;
    assert!(control(&mut app, 's').is_none());
    assert_eq!(app.status().unwrap().text, "Add an event title");
    assert_eq!(input_of(&app), Some("14:00"));
    assert_eq!(app.mutation_state, MutationState::Idle);
}

#[tokio::test]
async fn an_invalid_line_shows_its_first_warning_and_stays_open() {
    let mut app = typed("Plan in Kalender nowhere").await;
    assert!(control(&mut app, 's').is_none());
    assert_eq!(
        app.status().unwrap().text,
        "Calendar “nowhere” was not found"
    );
    assert_eq!(input_of(&app), Some("Plan in Kalender nowhere"));
}

#[tokio::test]
async fn a_second_control_s_while_saving_does_nothing() {
    let mut app = typed("Lunch").await;
    assert!(control(&mut app, 's').is_some());
    assert!(control(&mut app, 's').is_none());
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert_eq!(app.mode(), Mode::InsertLine);
    assert_eq!(app.mutation_state, MutationState::Saving);
    assert!(app.status().is_none());
}

#[tokio::test]
async fn a_read_only_calendar_name_is_an_error() {
    let mut app = typed("Plan in Kalender holidays").await;
    assert!(control(&mut app, 's').is_none());
    assert_eq!(
        app.status().unwrap().text,
        "Calendar “holidays” is read-only"
    );
}

#[tokio::test]
async fn the_save_rejects_a_calendar_that_turned_read_only() {
    let mut app = typed("Lunch").await;
    let draft = app.parse_insert_line().draft.unwrap();
    for calendar in &mut app.snapshot.calendars {
        calendar.permissions.can_create_events = false;
    }
    assert!(app.create_inserted_event(draft).is_none());
    assert_eq!(app.status().unwrap().text, "Calendar is read-only");
    assert_eq!(app.mutation_state, MutationState::Idle);
}

#[tokio::test]
async fn enter_opens_the_full_editor_with_a_timed_draft() {
    let mut app = typed("9-10:30 Standup @ Room 3 in Kalender personal / Agenda").await;
    assert!(press(&mut app, KeyCode::Enter).is_none());
    let Some(Modal::Form(form)) = app.modal() else {
        panic!("Enter must open the event form");
    };
    assert_eq!(form.title.text(), "Standup");
    assert_eq!(form.start.text(), "2026-09-10 09:00");
    assert_eq!(form.end.text(), "2026-09-10 10:30");
    assert!(!form.all_day);
    assert_eq!(form.location.text(), "Room 3");
    assert_eq!(form.notes.text(), "Agenda");
    assert_eq!(app.snapshot.calendars[form.calendar_index].id, "personal");
    assert_eq!(form.time_zone.text(), "Europe/Berlin");
    assert!(form.dirty);
    assert_eq!(form.alarm_state, AlarmEditorState::new_event());
    // The editor replaces the line, so one Esc goes back to the calendar.
    app.leave_modal();
    assert!(app.modal().is_none());
}

#[tokio::test]
async fn the_editor_saves_a_time_in_the_repeated_hour_like_the_insert_line() {
    // On 25 October 2026, Berlin repeats the hour from 02:00 to 03:00.
    let line_save = async |enter: bool| {
        let mut app = app_on_fixed_day().await;
        app.active_date = date(2026, 10, 25);
        press(&mut app, KeyCode::Char('a'));
        for character in "Lauf 2:30".chars() {
            press(&mut app, KeyCode::Char(character));
        }
        if enter {
            assert!(press(&mut app, KeyCode::Enter).is_none());
            assert_eq!(app.mode(), Mode::Form);
        }
        created(control(&mut app, 's')).time.as_timed_range()
    };
    let expected = Some((
        crate::test_time::utc(2026, 10, 25, 0, 30, 0),
        crate::test_time::utc(2026, 10, 25, 1, 30, 0),
    ));
    assert_eq!(line_save(false).await, expected);
    assert_eq!(line_save(true).await, expected);
}

#[tokio::test]
async fn enter_opens_the_full_editor_with_an_all_day_draft() {
    let mut app = typed("Geburtstag Anna").await;
    press(&mut app, KeyCode::Enter);
    let Some(Modal::Form(form)) = app.modal() else {
        panic!("Enter must open the event form");
    };
    assert_eq!(form.title.text(), "Geburtstag Anna");
    assert_eq!(
        (form.start.text(), form.end.text()),
        ("2026-09-10", "2026-09-10")
    );
    assert!(form.all_day);
    assert_eq!(app.snapshot.calendars[form.calendar_index].id, "work");
    assert_eq!(form.alarm_state, AlarmEditorState::from_existing(&[]));
}

#[tokio::test]
async fn enter_keeps_an_empty_title_for_the_editor() {
    let mut app = typed("14:00").await;
    press(&mut app, KeyCode::Enter);
    let Some(Modal::Form(form)) = app.modal() else {
        panic!("Enter must open the event form for an incomplete line");
    };
    assert_eq!(form.title.text(), "");
    assert_eq!(form.start.text(), "2026-09-10 14:00");
    assert_eq!(app.status().unwrap().text, "Add an event title");
}

#[tokio::test]
async fn enter_without_a_draft_shows_the_first_warning() {
    let mut app = typed("25:00 Run").await;
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert_eq!(app.status().unwrap().text, "“25:00” is not a valid time");
    assert_eq!(input_of(&app), Some("25:00 Run"));
}

#[tokio::test]
async fn control_s_saves_an_all_day_line_without_an_alarm() {
    let mut app = typed("Geburtstag Anna").await;
    assert!(created(control(&mut app, 's')).alarms.is_empty());
}

#[tokio::test]
async fn enter_with_an_unknown_calendar_opens_the_first_calendar_that_takes_events() {
    let mut app = typed("Lunch @ Cafe in Kalender nowhere").await;
    assert!(press(&mut app, KeyCode::Enter).is_none());
    let Some(Modal::Form(form)) = app.modal() else {
        panic!("Enter must open the event form, so that the user can pick the calendar");
    };
    assert_eq!(form.title.text(), "Lunch");
    assert_eq!(form.location.text(), "Cafe");
    assert_eq!(app.snapshot.calendars[form.calendar_index].id, "work");
    assert_eq!(
        app.status().unwrap().text,
        "Calendar “nowhere” was not found"
    );
}

#[tokio::test]
async fn enter_without_a_calendar_that_takes_events_shows_the_warning() {
    let mut app = typed("Lunch").await;
    for calendar in &mut app.snapshot.calendars {
        calendar.permissions.can_create_events = false;
    }
    assert!(press(&mut app, KeyCode::Enter).is_none());
    assert_eq!(app.status().unwrap().text, "No calendar takes new events");
    assert_eq!(input_of(&app), Some("Lunch"));
}

#[tokio::test]
async fn the_parse_without_an_open_insert_line_parses_an_empty_line() {
    let app = app_on_fixed_day().await;
    assert_eq!(app.mode(), Mode::Normal);
    let preview = app.parse_insert_line();
    assert_eq!(preview.status, InsertLineStatus::Incomplete);
    let draft = preview
        .draft
        .expect("an empty line still gives an all-day draft");
    assert_eq!(draft.title, "");
    assert_eq!(
        draft.time,
        EventTimeInput::AllDay {
            start_date: FIXED_DAY,
            end_date_exclusive: FIXED_DAY.tomorrow().unwrap(),
        }
    );
}

#[tokio::test]
async fn control_s_saves_the_repeat_and_the_multi_day_end() {
    // `FIXED_DAY` is a Thursday, so a repeat on Mondays starts on the next Monday.
    let mut app = typed("Urlaub 3 Tage jeden Mo 4 mal").await;
    let event = created(control(&mut app, 's'));
    assert_eq!(event.title, "Urlaub");
    let monday = date(2026, 9, 14);
    assert_eq!(
        event.time,
        EventTimeInput::AllDay {
            start_date: monday,
            end_date_exclusive: date(2026, 9, 17),
        }
    );
    assert_eq!(
        event.recurrence,
        [RecurrenceRule {
            frequency: RecurrenceFrequency::Weekly,
            interval: 1,
            days_of_week: vec!["MO".into()],
            occurrence_count: Some(4),
            end_date: None,
        }]
    );
}

#[tokio::test]
async fn control_s_saves_a_timed_repeat_with_an_interval() {
    let mut app = typed("Yoga um 18 alle 2 Wochen").await;
    let event = created(control(&mut app, 's'));
    let EventTimeInput::Timed { start, .. } = event.time else {
        panic!("a timed event");
    };
    assert_eq!(berlin_local(start), "2026-09-10 18:00");
    assert_eq!(
        event.recurrence,
        [RecurrenceRule {
            frequency: RecurrenceFrequency::Weekly,
            interval: 2,
            days_of_week: vec!["TH".into()],
            occurrence_count: None,
            end_date: None,
        }]
    );
}

#[tokio::test]
async fn enter_opens_the_editor_with_the_repeat_rows_filled() {
    let mut app = typed("Yoga um 18 jeden Mo und Do 5 mal").await;
    press(&mut app, KeyCode::Enter);
    let Some(Modal::Form(form)) = app.modal() else {
        panic!("Enter must open the event form");
    };
    assert_eq!(form.start.text(), "2026-09-10 18:00");
    let RecurrenceEditorState::Structured(data) = &form.recurrence else {
        panic!("a structured repeat: {:?}", form.recurrence);
    };
    assert_eq!(data.rule.frequency, RecurrenceFrequency::Weekly);
    assert_eq!(data.rule.interval, 1);
    assert_eq!(data.end_mode, RecurrenceEndMode::AfterOccurrences);
    assert_eq!(data.occurrence_count_buffer.text(), "5");
    assert_eq!(data.validated_occurrence_count, Some(5));
    assert_eq!(
        form.weekday_selection,
        BTreeSet::from([WeekdayCursor::Monday, WeekdayCursor::Thursday])
    );
    assert_eq!(form.weekday_cursor, WeekdayCursor::Monday);
}

#[tokio::test]
async fn enter_opens_the_editor_with_the_interval_and_the_multi_day_dates() {
    let mut app = typed("Gießen alle 3 Tage für 2 Tage").await;
    press(&mut app, KeyCode::Enter);
    let Some(Modal::Form(form)) = app.modal() else {
        panic!("Enter must open the event form");
    };
    assert_eq!(
        (form.start.text(), form.end.text()),
        ("2026-09-10", "2026-09-11")
    );
    assert!(form.all_day);
    let RecurrenceEditorState::Structured(data) = &form.recurrence else {
        panic!("a structured repeat: {:?}", form.recurrence);
    };
    assert_eq!(data.rule.frequency, RecurrenceFrequency::Daily);
    assert_eq!(data.rule.interval, 3);
    assert_eq!(data.end_mode, RecurrenceEndMode::Never);
    assert!(form.weekday_selection.is_empty());
}

#[tokio::test]
async fn enter_without_a_repeat_opens_the_editor_without_one() {
    let mut app = typed("Lunch").await;
    press(&mut app, KeyCode::Enter);
    let Some(Modal::Form(form)) = app.modal() else {
        panic!("Enter must open the event form");
    };
    assert_eq!(form.recurrence, RecurrenceEditorState::none());
}

#[tokio::test]
async fn control_s_refuses_an_event_longer_than_its_repeat() {
    let mut app = typed("Urlaub 3 Tage täglich").await;
    assert!(control(&mut app, 's').is_none());
    assert_eq!(
        app.status().unwrap().text,
        "An event of 3 days cannot repeat daily"
    );
    assert_eq!(app.mode(), Mode::InsertLine);
    assert_eq!(app.mutation_state, MutationState::Idle);
}

#[tokio::test]
async fn enter_opens_the_editor_with_the_length_and_the_repeat_that_conflict() {
    let mut app = typed("Messe 10 Tage wöchentlich").await;
    press(&mut app, KeyCode::Enter);
    let Some(Modal::Form(form)) = app.modal() else {
        panic!("Enter must open the event form");
    };
    assert_eq!(
        (form.start.text(), form.end.text()),
        ("2026-09-10", "2026-09-19")
    );
    let RecurrenceEditorState::Structured(data) = &form.recurrence else {
        panic!("a structured repeat: {:?}", form.recurrence);
    };
    assert_eq!(data.rule.frequency, RecurrenceFrequency::Weekly);
    assert_eq!(
        app.status().unwrap().text,
        "An event of 10 days cannot repeat weekly"
    );
}
