use super::{draft::parse_local, *};
use crate::{
    app::{
        App, AppCommand, ClockZone, Modal, Mode,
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
use chrono::TimeZone;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

mod flows;
mod form;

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
            Utc::now() - Duration::days(1),
            Utc::now() + Duration::days(1),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == "mock-standup")
        .unwrap();
    (calendars, event)
}
