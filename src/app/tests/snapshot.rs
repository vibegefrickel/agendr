use super::*;
use crate::app::test_support::app_on_fixed_day;
use crate::test_time::EventsInRange as _;
use jiff::{SignedDuration, civil::date};

fn recurring_occurrences(source: &Event) -> Vec<Event> {
    (1..=5)
        .map(|index| {
            let mut event = source.clone();
            event.id = format!("A{index}");
            event.start = source.start + SignedDuration::from_hours(24 * (i64::from(index - 1)));
            event.end = event.start + SignedDuration::from_mins(30);
            event
        })
        .collect()
}

#[tokio::test]
async fn mutation_response_identity_is_preferred_after_a_split_snapshot() {
    let (mut app, _) = app_with_mock_events().await;
    let occurrences = recurring_occurrences(&app.snapshot.events[0]);
    app.snapshot.events = occurrences.clone();
    app.zoom = Zoom::Days(7);
    app.selected_event = 2;
    let mut replacement = occurrences[2].clone();
    replacement.id = "B3".into();
    let mut refreshed = vec![occurrences[0].clone(), occurrences[1].clone(), replacement];
    for (index, occurrence) in occurrences.iter().enumerate().skip(3) {
        let mut event = occurrence.clone();
        event.id = format!("B{}", index + 1);
        refreshed.push(event);
    }

    let draft = EventDraft::new_fixed(occurrences[2].calendar_id.clone(), app.active_date);
    let session = dispatch_session(
        &mut app,
        EventMutation::Update {
            event: draft,
            span: EventSpan::FutureEvents,
            recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
            alarms: crate::model::AlarmMutation::Preserve,
            time_mutation: crate::model::EventTimeMutation::Preserve,
        },
    );
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: "B3".into(),
            before_interval: (occurrences[2].start, occurrences[2].end),
            after_interval: (occurrences[2].start, occurrences[2].end),
            recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
        },
    });
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: refreshed,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(app.clock.zoned_now().timestamp()),
    }));
    assert_eq!(app.selected_event_ref().unwrap().id, "B3");
}

#[tokio::test]
async fn removed_recurring_selection_clears_the_focus() {
    let (mut app, _) = app_with_mock_events().await;
    let occurrences = recurring_occurrences(&app.snapshot.events[0]);
    app.snapshot.events = occurrences.clone();
    app.zoom = Zoom::Days(7);
    app.selected_event = 2;
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: occurrences[..2].to_vec(),
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(app.clock.zoned_now().timestamp()),
    }));
    assert_eq!(app.mode(), Mode::Normal);
    assert!(app.selected_event_ref().is_none());
}

#[tokio::test]
async fn empty_snapshot_clears_a_deleted_recurring_selection_safely() {
    let (mut app, _) = app_with_mock_events().await;
    app.snapshot.events = recurring_occurrences(&app.snapshot.events[0]);
    app.zoom = Zoom::Agenda;
    app.selected_event = 2;
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(app.clock.zoned_now().timestamp()),
    }));
    assert!(app.selected_event_ref().is_none());
    assert_eq!(app.selected_event, usize::MAX);
}

#[test]
fn backend_updates_do_not_reset_interaction_state() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.zoom = Zoom::Month;
    app.active_date = date(2030, 10, 1);
    app.selected_event = 3;
    app.timeline_start_minute = 600;
    open_search(&mut app, "planning");

    app.apply_update(WorkerUpdate::BackendState(BackendState::Restarting));

    assert_eq!(app.backend.state, BackendState::Restarting);
    assert_eq!(app.zoom, Zoom::Month);
    assert_eq!(app.active_date, date(2030, 10, 1));
    assert_eq!(app.selected_event, 3);
    assert_eq!(app.timeline_start_minute, 600);
    assert_eq!(app.query_list().unwrap().query.text(), "planning");
}

#[tokio::test]
async fn snapshot_refresh_preserves_the_selected_event_id() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let events = backend
        .events(
            Timestamp::now() - SignedDuration::from_hours(7 * 24),
            Timestamp::now() + SignedDuration::from_hours(7 * 24),
            &[],
        )
        .await
        .unwrap();
    let snapshot = Snapshot {
        calendars,
        events: events.clone(),
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Timestamp::now()),
    };
    let mut app = App::new(Config::default(), snapshot);
    app.selected_event = 1;
    let selected_id = app.selected_event_ref().unwrap().id.clone();

    let mut refreshed = events;
    refreshed.reverse();
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: refreshed,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Timestamp::now()),
    }));

    assert_eq!(app.selected_event_ref().unwrap().id, selected_id);
}

#[tokio::test]
async fn refresh_removal_clears_selection_instead_of_reusing_its_index() {
    let (mut app, _) = app_with_mock_events().await;
    app.zoom = Zoom::Days(1);
    let date = app.snapshot.events[0].display_start_date_in(&app.clock.zone());
    app.active_date = date;
    let mut selected = app.snapshot.events[0].clone();
    selected.id = "selected-to-remove".into();
    let mut neighbour = selected.clone();
    neighbour.id = "unrelated-neighbour".into();
    neighbour.start += SignedDuration::from_mins(15);
    neighbour.end += SignedDuration::from_mins(15);
    app.snapshot.events = vec![selected, neighbour.clone()];
    app.selected_event = 0;
    app.apply_update(WorkerUpdate::BackendState(BackendState::Restarting));
    app.apply_update(WorkerUpdate::BackendState(BackendState::Connected));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: vec![neighbour],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(app.clock.zoned_now().timestamp()),
    }));
    assert!(app.selected_event_ref().is_none());
    assert_ne!(app.selected_event, 0);
}

/// Gives a snapshot with the app events and the given calendars.
fn snapshot_with_calendars(app: &App, calendars: Vec<CalendarInfo>) -> Snapshot {
    Snapshot {
        calendars,
        events: app.snapshot.events.clone(),
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Timestamp::now()),
    }
}

#[tokio::test]
async fn the_open_form_follows_its_calendar_when_the_calendar_order_changes() {
    let mut app = app_on_fixed_day().await;
    app.begin_new_form();
    let form_index = app.event_form().unwrap().calendar_index;
    let form_calendar_id = app.snapshot.calendars[form_index].id.clone();

    let mut reordered = app.snapshot.calendars.clone();
    reordered.reverse();
    let expected_index = reordered
        .iter()
        .position(|calendar| calendar.id == form_calendar_id)
        .unwrap();
    assert_ne!(expected_index, form_index);
    app.apply_update(WorkerUpdate::Snapshot(snapshot_with_calendars(
        &app, reordered,
    )));

    assert_eq!(app.event_form().unwrap().calendar_index, expected_index);
    assert!(app.status().is_none());
}

#[tokio::test]
async fn a_removed_form_calendar_gets_an_invalid_index_and_an_error() {
    let mut app = app_on_fixed_day().await;
    app.begin_new_form();
    app.clear_event_selection();
    let form_index = app.event_form().unwrap().calendar_index;
    let form_calendar_id = app.snapshot.calendars[form_index].id.clone();

    let mut remaining = app.snapshot.calendars.clone();
    remaining.retain(|calendar| calendar.id != form_calendar_id);
    let remaining_count = remaining.len();
    app.apply_update(WorkerUpdate::Snapshot(snapshot_with_calendars(
        &app, remaining,
    )));

    assert_eq!(app.event_form().unwrap().calendar_index, remaining_count);
    assert_eq!(
        app.visible_message(),
        Some(VisibleStatus::Error(
            "The draft calendar was removed; choose another calendar"
        ))
    );
}

#[tokio::test]
async fn a_form_without_its_calendar_never_saves_into_a_new_calendar() {
    let mut app = app_on_fixed_day().await;
    app.begin_new_form();
    app.clear_event_selection();
    app.event_form_mut().unwrap().title = "Lunch".into();
    let form_index = app.event_form().unwrap().calendar_index;
    let removed = app.snapshot.calendars[form_index].clone();

    let mut remaining = app.snapshot.calendars.clone();
    remaining.retain(|calendar| calendar.id != removed.id);
    app.apply_update(WorkerUpdate::Snapshot(snapshot_with_calendars(
        &app,
        remaining.clone(),
    )));
    let mut grown = remaining;
    grown.push(CalendarInfo {
        id: "new-calendar".into(),
        title: "New".into(),
        ..removed
    });
    let grown_count = grown.len();
    app.apply_update(WorkerUpdate::Snapshot(snapshot_with_calendars(&app, grown)));
    assert_eq!(app.event_form().unwrap().calendar_index, grown_count);

    let command = app.handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
    assert!(command.is_none());
    assert_eq!(
        app.visible_message(),
        Some(VisibleStatus::Error("Select a calendar"))
    );
}

#[tokio::test]
async fn a_removed_calendar_in_the_details_pane_returns_the_focus_to_the_list() {
    let mut app = app_on_fixed_day().await;
    app.selected_calendar = 0;
    app.clear_event_selection();
    app.open_calendar_manager();
    app.focus_calendar_details();
    assert_eq!(app.mode(), Mode::CalendarDetails);
    let removed_id = app.snapshot.calendars[0].id.clone();

    let mut remaining = app.snapshot.calendars.clone();
    remaining.retain(|calendar| calendar.id != removed_id);
    app.apply_update(WorkerUpdate::Snapshot(snapshot_with_calendars(
        &app, remaining,
    )));

    assert_eq!(app.mode(), Mode::CalendarManager);
    assert_eq!(
        app.visible_message(),
        Some(VisibleStatus::Notice("Selected calendar was removed"))
    );
}

#[tokio::test]
async fn a_removed_calendar_closes_the_details_form_below_the_help() {
    let mut app = app_on_fixed_day().await;
    app.selected_calendar = 0;
    app.clear_event_selection();
    app.open_calendar_manager();
    app.focus_calendar_details();
    app.enter_modal(Modal::Help { scroll: 0 });
    assert_eq!(app.mode(), Mode::Help);
    let removed_id = app.snapshot.calendars[0].id.clone();

    let mut remaining = app.snapshot.calendars.clone();
    remaining.retain(|calendar| calendar.id != removed_id);
    app.apply_update(WorkerUpdate::Snapshot(snapshot_with_calendars(
        &app, remaining,
    )));

    assert_eq!(app.mode(), Mode::CalendarManager);
    assert!(app.calendar_details().is_none());
    assert_eq!(app.modal_stack.len(), 1);
    assert_eq!(
        app.visible_message(),
        Some(VisibleStatus::Notice("Selected calendar was removed"))
    );
}

/// Applies a confirmed change and the snapshot after it, like the worker.
fn confirm_change(
    app: &mut App,
    mutation: EventMutation,
    effect: MutationEffect,
    events: Vec<Event>,
) {
    let session = dispatch_session(app, mutation);
    app.apply_update(WorkerUpdate::MutationSucceeded { session, effect });
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: app.snapshot.updated_at,
    }));
}

#[tokio::test]
async fn a_deleted_event_keeps_the_deleted_notice() {
    let mut app = app_on_fixed_day().await;
    app.selected_event = 0;
    let deleted = app.selected_event_ref().unwrap().clone();
    let events = app
        .snapshot
        .events
        .iter()
        .filter(|event| event.id != deleted.id)
        .cloned()
        .collect();
    let mutation = EventMutation::Delete {
        event_id: deleted.id.clone(),
        span: EventSpan::ThisEvent,
        recurrence_scope: None,
    };
    let effect = MutationEffect::Deleted {
        event_id: deleted.id,
        interval: (deleted.start, deleted.end),
        recurrence_scope: None,
    };
    confirm_change(&mut app, mutation, effect, events);
    assert!(app.selected_event_ref().is_none());
    assert_eq!(
        app.visible_message(),
        Some(VisibleStatus::Notice("Event deleted"))
    );
}

#[tokio::test]
async fn an_event_created_outside_the_view_keeps_the_created_notice() {
    let mut app = app_on_fixed_day().await;
    let timed = app
        .visible_events()
        .into_iter()
        .find(|event| !event.all_day);
    let mut created = timed.unwrap().clone();
    created.id = "created-on-saturday".into();
    created.start += SignedDuration::from_hours(48);
    created.end += SignedDuration::from_hours(48);
    let mut events = app.snapshot.events.clone();
    events.push(created.clone());
    let mutation = EventMutation::Create {
        event: EventDraft::new_fixed(created.calendar_id.clone(), date(2026, 9, 12)),
    };
    let effect = MutationEffect::Created {
        event_id: created.id.clone(),
        interval: (created.start, created.end),
    };
    confirm_change(&mut app, mutation, effect, events);
    assert!(app.selected_event_ref().is_none());
    assert_eq!(
        app.visible_message(),
        Some(VisibleStatus::Notice("Event created"))
    );
}

#[tokio::test]
async fn an_event_that_leaves_the_snapshot_shows_the_removed_notice() {
    let mut app = app_on_fixed_day().await;
    app.selected_event = 0;
    let removed = app.selected_event_ref().unwrap().id.clone();
    let events = app
        .snapshot
        .events
        .iter()
        .filter(|event| event.id != removed)
        .cloned()
        .collect();
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: app.snapshot.updated_at,
    }));
    assert!(app.selected_event_ref().is_none());
    assert_eq!(
        app.visible_message(),
        Some(VisibleStatus::Notice("Selected event was removed"))
    );
}

#[tokio::test]
async fn a_snapshot_from_before_a_calendar_toggle_keeps_the_toggled_state() {
    let mut app = app_on_fixed_day().await;
    app.selected_calendar = 0;
    let before = app.snapshot.calendars.clone();
    let was_enabled = before[0].enabled;
    app.toggle_selected_calendar().unwrap();

    // A window refresh read the cache before the worker stored the toggle.
    app.apply_update(WorkerUpdate::Snapshot(snapshot_with_calendars(
        &app,
        before.clone(),
    )));
    assert_eq!(app.snapshot.calendars[0].enabled, !was_enabled);

    // The snapshot of the stored toggle ends it, so a later change of another process shows.
    let mut stored = before.clone();
    stored[0].enabled = !was_enabled;
    app.apply_update(WorkerUpdate::Snapshot(snapshot_with_calendars(
        &app, stored,
    )));
    app.apply_update(WorkerUpdate::Snapshot(snapshot_with_calendars(
        &app, before,
    )));
    assert_eq!(app.snapshot.calendars[0].enabled, was_enabled);
}
