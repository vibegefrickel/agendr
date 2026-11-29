use super::{draft::parse_local, *};
use crate::test_time::EventsInRange as _;
use crate::{
    app::{
        App, AppCommand, Modal, Mode,
        history::MutationState,
        test_support::{
            app_on_fixed_day, app_with_mock_events, dispatch_session, event_mutation, key,
        },
        worker::{EventMutation, WorkerCommand, WorkerUpdate},
    },
    backend::CalendarBackend,
    config::Config,
    model::{
        Alarm, AlarmMutation, AuthorizationStatus, CalendarPermissions, EventMutationTarget,
        EventTimeInput, EventTimeMutation, Snapshot,
    },
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::{
    SignedDuration, Timestamp,
    civil::{Date, date},
};

mod fields;
mod flows;
mod form;
mod read_only;

/// Loads one of the September fixtures of the mock backend, which `app_with_mock_events` skips.
async fn september_event(backend: &crate::backend::MockBackend, id: &str) -> Event {
    backend
        .events(
            "2026-09-01T00:00:00Z".parse().unwrap(),
            "2026-10-01T00:00:00Z".parse().unwrap(),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == id)
        .unwrap()
}

/// Selects `field` in the open event form.
fn select_form_field(app: &mut App, field: FormField) {
    let form = app.event_form_mut().unwrap();
    form.selected = form
        .visible_fields()
        .iter()
        .position(|candidate| *candidate == field)
        .unwrap();
}

/// Presses Ctrl-S and gives the update that the form sends.
fn saved_update(app: &mut App) -> (EventDraft, AlarmMutation, EventTimeMutation) {
    let command = app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    let Some(EventMutation::Update {
        event,
        alarms,
        time_mutation,
        ..
    }) = event_mutation(command)
    else {
        panic!("an existing event must save as an update");
    };
    (event, alarms, time_mutation)
}

/// Loads the mock stand-up, the event that the save tests of `form.rs` edit.
async fn mock_standup() -> (Vec<CalendarInfo>, Event) {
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
        .into_iter()
        .find(|event| event.id == "mock-standup")
        .unwrap();
    (calendars, event)
}

/// Presses `code` without modifiers in the open form.
fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// Gives the open event form.
fn open_form(app: &App) -> &EventForm {
    app.event_form().expect("the event form must stay open")
}

/// Gives the structured repeat rule of the open form.
fn repeat_data(app: &App) -> &crate::app::recurrence_editor::RecurrenceEditorData {
    match &open_form(app).recurrence {
        RecurrenceEditorState::Structured(data) => data,
        other => panic!("the repeat rule must be structured, not {other:?}"),
    }
}

/// Opens a new event on the fixed day and selects `field`.
async fn new_form_at(field: FormField) -> App {
    let mut app = app_on_fixed_day().await;
    app.begin_new_form();
    select_form_field(&mut app, field);
    app
}

/// Opens a new event on the fixed day with a daily rule and selects `field`.
async fn daily_form_at(field: FormField) -> App {
    let mut app = new_form_at(FormField::Recurrence).await;
    press(&mut app, KeyCode::Right);
    assert_eq!(open_form(&app).recurrence.picker_label(), "Daily");
    select_form_field(&mut app, field);
    app
}

/// Gives the open event form for a change.
fn open_form_mut(app: &mut App) -> &mut EventForm {
    app.event_form_mut().expect("the event form must stay open")
}
