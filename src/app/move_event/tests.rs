use super::*;
use crate::test_time::{berlin, utc, zoned};
use crate::{
    app::{
        Clock, Mode, Zoom,
        test_support::{
            FIXED_DAY, app_on_fixed_day, app_with_mock_events, key, snapshot_event,
            snapshot_event_mut, status_text,
        },
    },
    backend::CalendarBackend,
    config::Config,
    model::Snapshot,
};
use jiff::{ToSpan as _, civil::date};

#[tokio::test]
async fn trusted_all_day_move_uses_floating_date_identity() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let event: Event = serde_json::from_value(serde_json::json!({
        "id": "trusted-reschedule-event",
        "calendarId": "personal",
        "title": "Holiday",
        "start": "2026-09-09T00:00:00Z",
        "end": "2026-09-10T00:00:00Z",
        "allDay": true,
        "allDayStartDate": "2026-09-10",
        "allDayEndDateExclusive": "2026-09-11",
    }))
    .unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars,
            events: vec![event],
            ..Snapshot::default()
        },
    );
    app.zoom = Zoom::Days(1);
    app.active_date = date(2026, 9, 10);
    let Some(AppCommand::Event(EventMutation::Update {
        time_mutation:
            EventTimeMutation::ReplaceAllDay {
                start_date,
                end_date_exclusive,
            },
        ..
    })) = app.move_selected_event(1, 0)
    else {
        panic!("trusted all-day movement must generate an update request");
    };
    assert_eq!(start_date, date(2026, 9, 11));
    assert_eq!(end_date_exclusive, date(2026, 9, 12));
}

#[tokio::test]
async fn moving_by_a_day_keeps_the_local_time_across_a_dst_change() {
    let (mut app, _) = app_with_mock_events().await;
    let berlin = berlin();
    let start = zoned(&berlin, date(2026, 10, 24).at(9, 0, 0, 0));
    app.clock = Clock::Fixed(start.clone());
    app.zoom = Zoom::Days(1);
    app.active_date = start.date();
    let id = {
        let event = snapshot_event_mut(&mut app, "mock-review");
        event.start = start.timestamp();
        event.end = event.start + SignedDuration::from_hours(1);
        event.id.clone()
    };
    app.select_visible_event_id(&id);
    let Some(AppCommand::Event(EventMutation::Update { event: draft, .. })) =
        app.move_selected_event(1, 0)
    else {
        panic!("a timed move must produce an update request");
    };
    let (moved_start, _) = draft.time.as_timed_range().unwrap();
    assert_eq!(moved_start.to_zoned_datetime(berlin.clone()).hour(), 9);
    assert_eq!(moved_start.to_zoned_datetime(berlin).day(), 25);
}

#[tokio::test]
async fn a_day_move_across_a_dst_change_keeps_the_start_time_and_the_duration() {
    let (mut app, _) = app_with_mock_events().await;
    let berlin = berlin();
    // 24 Oct 01:00-04:00 is 3 hours. On 25 Oct, the same wall-clock range is 4 hours.
    let start = zoned(&berlin, date(2026, 10, 24).at(1, 0, 0, 0));
    app.clock = Clock::Fixed(start.clone());
    app.zoom = Zoom::Days(1);
    app.active_date = start.date();
    let id = {
        let event = snapshot_event_mut(&mut app, "mock-review");
        event.start = start.timestamp();
        event.end = event.start + SignedDuration::from_hours(3);
        event.id.clone()
    };
    app.select_visible_event_id(&id);
    let Some(AppCommand::Event(EventMutation::Update { event: draft, .. })) =
        app.move_selected_event(1, 0)
    else {
        panic!("a day move across a DST change must produce an update request");
    };
    let (moved_start, moved_end) = draft.time.as_timed_range().unwrap();
    let expected = zoned(&berlin, date(2026, 10, 25).at(1, 0, 0, 0)).timestamp();
    assert_eq!(moved_start, expected);
    assert_eq!(moved_end - moved_start, SignedDuration::from_hours(3));
    assert!(app.status().is_none());
}

#[tokio::test]
async fn move_action_preserves_timed_duration_and_records_the_typed_update() {
    let (mut app, backend) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let target = EventMoveTarget::Timed {
        start: event.start + SignedDuration::from_hours(3),
        end: event.end + SignedDuration::from_hours(3),
    };
    let Some(AppCommand::Event(EventMutation::Update {
        event: draft,
        span,
        recurrence_scope: scope,
        alarms,
        time_mutation: mutation,
    })) = app.execute_action(UserAction::MoveEvent {
        event_id: event.id.clone(),
        target,
    })
    else {
        panic!("timed movement must produce an update request");
    };
    assert_eq!(
        draft.time.as_timed_range(),
        Some((
            event.start + SignedDuration::from_hours(3),
            event.end + SignedDuration::from_hours(3)
        ))
    );
    assert_eq!(span, EventSpan::ThisEvent);
    assert_eq!(scope, None);
    assert_eq!(alarms, AlarmMutation::Preserve);
    assert_eq!(mutation, EventTimeMutation::ReplaceLegacy);

    backend
        .update_event(draft, span, alarms, mutation)
        .await
        .unwrap();
    assert_eq!(
        backend
            .last_updated_time()
            .and_then(|time| time.as_timed_range()),
        Some((
            event.start + SignedDuration::from_hours(3),
            event.end + SignedDuration::from_hours(3)
        ))
    );
}

#[tokio::test]
async fn move_action_rejects_legacy_read_only_and_stale_events() {
    let (mut app, _) = app_with_mock_events().await;
    let legacy = Event {
        all_day: true,
        all_day_start_date: None,
        all_day_end_date_exclusive: None,
        ..app.snapshot.events[1].clone()
    };
    app.snapshot.events = vec![legacy.clone()];
    app.execute_action(UserAction::MoveEvent {
        event_id: legacy.id.clone(),
        target: EventMoveTarget::AllDay {
            start_date: date(2026, 9, 12),
            end_date_exclusive: date(2026, 9, 13),
        },
    });
    assert_eq!(
        status_text(&app),
        Some("Legacy all-day events must be refreshed before moving")
    );

    let (mut app, _) = app_with_mock_events().await;
    app.snapshot
        .calendars
        .iter_mut()
        .find(|calendar| calendar.id == "work")
        .unwrap()
        .is_writable = false;
    let event = app.snapshot.events[1].clone();
    app.execute_action(UserAction::MoveEvent {
        event_id: event.id,
        target: EventMoveTarget::Timed {
            start: event.start + SignedDuration::from_hours(1),
            end: event.end + SignedDuration::from_hours(1),
        },
    });
    assert_eq!(status_text(&app), Some("This calendar is read-only"));

    let now = app.clock.zoned_now().timestamp();
    app.execute_action(UserAction::MoveEvent {
        event_id: "removed-event".into(),
        target: EventMoveTarget::Timed {
            start: now,
            end: now + SignedDuration::from_hours(1),
        },
    });
    assert_eq!(status_text(&app), Some("Event no longer exists"));
}

#[tokio::test]
async fn recurring_move_requires_and_uses_an_explicit_scope() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app.snapshot.events[0].clone();
    app.execute_action(UserAction::MoveEvent {
        event_id: event.id.clone(),
        target: EventMoveTarget::Timed {
            start: event.start + SignedDuration::from_hours(2),
            end: event.end + SignedDuration::from_hours(2),
        },
    });
    assert_eq!(app.mode(), Mode::RecurringEditScope);
    let Some(AppCommand::Event(EventMutation::Update {
        span,
        recurrence_scope: scope,
        ..
    })) = app.handle_key(key('2'))
    else {
        panic!("future recurring move must produce an update request");
    };
    assert_eq!(span, EventSpan::FutureEvents);
    assert_eq!(scope, Some(RecurrenceMutationScope::FutureEvents));
}

#[tokio::test]
async fn resize_keeps_the_start_and_reports_each_rejected_event() {
    let status = |app: &App| app.status().map(|status| status.text.clone());
    let mut app = app_on_fixed_day().await;
    assert!(app.select_visible_event_id("mock-review"));
    let event = app.selected_event_ref().unwrap().clone();
    let Some(AppCommand::Event(EventMutation::Update {
        event: draft,
        span,
        recurrence_scope,
        alarms,
        time_mutation,
    })) = app.resize_selected_event(30)
    else {
        panic!("a timed resize must produce an update request");
    };
    assert_eq!(
        draft.time.as_timed_range(),
        Some((event.start, event.end + SignedDuration::from_mins(30)))
    );
    assert_eq!(draft.occurrence_id.as_deref(), Some("mock-review"));
    assert_eq!(span, EventSpan::ThisEvent);
    assert_eq!(recurrence_scope, None);
    assert_eq!(alarms, AlarmMutation::Preserve);
    assert_eq!(time_mutation, EventTimeMutation::ReplaceLegacy);

    assert!(app.resize_selected_event(-60).is_none());
    assert_eq!(
        status(&app).as_deref(),
        Some("Event duration must remain positive")
    );

    assert!(app.select_visible_event_id("mock-all-day-one"));
    assert!(app.resize_selected_event(15).is_none());
    assert_eq!(
        status(&app).as_deref(),
        Some("Use the event editor for recurring or all-day events")
    );

    app.clear_event_selection();
    assert!(app.resize_selected_event(15).is_none());
    assert_eq!(status(&app).as_deref(), Some("Select an event first"));

    app.snapshot
        .calendars
        .iter_mut()
        .find(|calendar| calendar.id == event.calendar_id)
        .unwrap()
        .is_writable = false;
    assert!(app.select_visible_event_id("mock-review"));
    assert!(app.resize_selected_event(15).is_none());
    assert_eq!(status(&app).as_deref(), Some("This calendar is read-only"));
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn all_day_move_of_an_event_without_a_valid_interval_reports_it() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    // The provider sends `end == start`, but trusted calendar dates.
    let event: Event = serde_json::from_value(serde_json::json!({
        "id": "empty-interval-event",
        "calendarId": "personal",
        "title": "Broken holiday",
        "start": "2026-09-10T00:00:00Z",
        "end": "2026-09-10T00:00:00Z",
        "allDay": true,
        "allDayStartDate": "2026-09-10",
        "allDayEndDateExclusive": "2026-09-11",
    }))
    .unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars,
            events: vec![event],
            ..Snapshot::default()
        },
    );
    app.zoom = Zoom::Days(1);
    app.active_date = date(2026, 9, 10);
    let command = app.execute_action(UserAction::MoveEvent {
        event_id: "empty-interval-event".into(),
        target: EventMoveTarget::AllDay {
            start_date: date(2026, 9, 11),
            end_date_exclusive: date(2026, 9, 12),
        },
    });
    assert!(command.is_none());
    assert_eq!(
        status_text(&app),
        Some("This event has no valid time interval")
    );
}

#[tokio::test]
async fn moves_in_the_repeated_dst_hour_keep_the_instant_and_the_fold() {
    let berlin = berlin();
    let zone = &berlin;
    let utc = |year, month, day, hour| utc(year, month, day, hour, 30, 0);
    // 2026-10-25 02:30 exists twice in Berlin: 00:30 UTC (CEST) and 01:30 UTC (CET).
    let (first, second) = (utc(2026, 10, 25, 0), utc(2026, 10, 25, 1));
    assert_eq!(shift_local_days(zone, second, 0), second);
    assert_eq!(shift_local_days(zone, second, 1), utc(2026, 10, 26, 1));
    // 364 days earlier is 2025-10-26, the fall-back night of 2025.
    assert_eq!(shift_local_days(zone, first, -364), utc(2025, 10, 26, 0));
    assert_eq!(shift_local_days(zone, second, -364), utc(2025, 10, 26, 1));

    let (mut app, _) = app_with_mock_events().await;
    app.clock = Clock::Fixed(second.to_zoned_datetime(berlin.clone()));
    app.zoom = Zoom::Days(1);
    app.active_date = date(2026, 10, 25);
    let id = {
        let event = snapshot_event_mut(&mut app, "mock-review");
        event.start = second;
        event.end = second + SignedDuration::from_hours(1);
        event.id.clone()
    };
    app.select_visible_event_id(&id);
    let Some(AppCommand::Event(EventMutation::Update { event: draft, .. })) =
        app.resize_selected_event(15)
    else {
        panic!("a timed resize must produce an update request");
    };
    assert_eq!(
        draft.time.as_timed_range(),
        Some((second, second + SignedDuration::from_mins(75)))
    );
}

#[tokio::test]
async fn a_day_move_into_a_dst_gap_falls_back_to_twenty_four_hours() {
    let app = app_on_fixed_day().await;
    // 02:30 on 28 March 2026 exists. 02:30 on 29 March 2026 is in the spring-forward gap.
    let instant = zoned(&berlin(), date(2026, 3, 28).at(2, 30, 0, 0)).timestamp();
    assert_eq!(
        shift_local_days(&app.clock.zone(), instant, 1),
        instant + SignedDuration::from_hours(24)
    );
}

#[tokio::test]
async fn a_keyboard_move_reports_a_missing_selection_and_an_all_day_event_without_a_target() {
    let mut app = app_on_fixed_day().await;
    app.clear_event_selection();
    assert!(app.move_selected_event(1, 0).is_none());
    assert_eq!(status_text(&app), Some("Select an event first"));

    assert!(app.select_visible_event_id("mock-all-day-one"));
    // 100 million days pass the last date that `Date` holds.
    assert!(app.move_selected_event(100_000_000, 0).is_none());
    assert_eq!(status_text(&app), Some("All-day move is out of range"));

    app.active_date = FIXED_DAY + 5.days();
    assert!(app.select_visible_event_id("mock-all-day-legacy"));
    assert!(app.move_selected_event(1, 0).is_none());
    assert_eq!(
        status_text(&app),
        Some("Legacy all-day events must be refreshed before moving")
    );
}

#[tokio::test]
async fn a_move_target_of_the_wrong_kind_or_another_span_is_rejected() {
    let mut app = app_on_fixed_day().await;
    let all_day = snapshot_event(&app, "mock-all-day-one");
    let (start_date, end_date_exclusive) = all_day.all_day_date_range().unwrap();
    assert!(
        app.execute_action(UserAction::MoveEvent {
            event_id: all_day.id.clone(),
            target: EventMoveTarget::Timed {
                start: all_day.start,
                end: all_day.end,
            },
        })
        .is_none()
    );
    assert_eq!(
        status_text(&app),
        Some("All-day events require a calendar-date move target")
    );

    assert!(
        app.execute_action(UserAction::MoveEvent {
            event_id: all_day.id,
            target: EventMoveTarget::AllDay {
                start_date: start_date + 1.day(),
                end_date_exclusive: end_date_exclusive + 2.days(),
            },
        })
        .is_none()
    );
    assert_eq!(
        status_text(&app),
        Some("All-day moves must preserve the calendar-date span")
    );

    let timed = snapshot_event(&app, "mock-review");
    assert!(
        app.execute_action(UserAction::MoveEvent {
            event_id: timed.id,
            target: EventMoveTarget::Timed {
                start: timed.start + SignedDuration::from_hours(1),
                end: timed.end + SignedDuration::from_hours(2),
            },
        })
        .is_none()
    );
    assert_eq!(
        status_text(&app),
        Some("Timed moves must preserve event duration")
    );
}

#[tokio::test]
async fn a_repeated_key_move_waits_for_the_snapshot_of_the_last_change() {
    let mut app = app_on_fixed_day().await;
    assert!(app.select_visible_event_id("mock-review"));
    let event = app.selected_event_ref().unwrap().clone();
    let first = app.move_selected_event(0, 15).unwrap();
    let crate::app::worker::WorkerCommand::MutateEvent { session, .. } = app.dispatch(first) else {
        panic!("a key move must send an event change");
    };
    // The snapshot still holds the old time, so a second key gives no update.
    assert!(app.move_selected_event(0, 15).is_none());
    assert!(app.resize_selected_event(15).is_none());

    let moved = (
        event.start + SignedDuration::from_mins(15),
        event.end + SignedDuration::from_mins(15),
    );
    app.apply_update(crate::app::worker::WorkerUpdate::MutationSucceeded {
        session,
        effect: crate::app::worker::MutationEffect::Updated {
            event_id: event.id.clone(),
            before_interval: (event.start, event.end),
            after_interval: moved,
            recurrence_scope: None,
        },
    });
    assert!(app.move_selected_event(0, 15).is_none());
    assert_eq!(app.undo_stack.len(), 1);

    let mut snapshot = app.snapshot.clone();
    let row = snapshot
        .events
        .iter_mut()
        .find(|row| row.id == event.id)
        .unwrap();
    (row.start, row.end) = moved;
    app.apply_update(crate::app::worker::WorkerUpdate::Snapshot(snapshot));
    let Some(AppCommand::Event(EventMutation::Update { event: draft, .. })) =
        app.move_selected_event(0, 15)
    else {
        panic!("a key move after the snapshot must produce an update request");
    };
    assert_eq!(
        draft.time.as_timed_range(),
        Some((
            moved.0 + SignedDuration::from_mins(15),
            moved.1 + SignedDuration::from_mins(15)
        ))
    );
}

#[tokio::test]
async fn the_editor_and_a_drop_wait_for_the_snapshot_of_the_last_change() {
    let mut app = app_on_fixed_day().await;
    assert!(app.select_visible_event_id("mock-review"));
    let event = app.selected_event_ref().unwrap().clone();
    let first = app.move_selected_event(0, 15).unwrap();
    app.dispatch(first);

    // The form would keep the old start, and the helper would not find the occurrence.
    app.begin_edit_event(event.clone());
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(
        status_text(&app),
        Some(crate::app::event_form::CHANGE_PENDING)
    );

    app.drag_session.event_id = Some(event.id);
    assert!(app.drop_drag_session().is_none());
}

#[tokio::test]
async fn a_delete_and_a_duplicate_wait_for_the_snapshot_of_the_last_change() {
    let mut app = app_on_fixed_day().await;
    assert!(app.select_visible_event_id("mock-review"));
    let event = app.selected_event_ref().unwrap().clone();
    let first = app.move_selected_event(0, 15).unwrap();
    app.dispatch(first);

    // A delete would record the old time for its undo.
    assert!(app.begin_delete_event(event.clone(), false).is_none());
    assert_eq!(app.undo_stack.len(), 0);
    assert_eq!(
        status_text(&app),
        Some(crate::app::event_form::CHANGE_PENDING)
    );

    app.clear_status();
    app.begin_duplicate_event(&event);
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(
        status_text(&app),
        Some(crate::app::event_form::CHANGE_PENDING)
    );
}

#[tokio::test]
async fn a_minute_key_move_of_an_all_day_event_sends_nothing() {
    let mut app = app_on_fixed_day().await;
    assert!(app.select_visible_event_id("mock-all-day-one"));
    assert!(app.handle_key(key('J')).is_none());
    assert!(app.handle_key(key('K')).is_none());
    assert_eq!(app.undo_stack.len(), 0);

    // A recurring event asks no scope question for a move that changes nothing.
    snapshot_event_mut(&mut app, "mock-all-day-one").has_recurrence = true;
    assert!(app.handle_key(key('J')).is_none());
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn a_move_of_a_zero_length_event_points_to_the_editor() {
    let mut app = app_on_fixed_day().await;
    let event = snapshot_event_mut(&mut app, "mock-review");
    event.end = event.start;
    assert!(app.select_visible_event_id("mock-review"));
    assert!(app.move_selected_event(0, 15).is_none());
    assert_eq!(
        status_text(&app),
        Some("Use the event editor to give this event an end after its start")
    );
}

#[tokio::test]
async fn a_failed_refresh_after_a_key_move_lets_the_next_key_move() {
    let mut app = app_on_fixed_day().await;
    assert!(app.select_visible_event_id("mock-review"));
    let event = app.selected_event_ref().unwrap().clone();
    let first = app.move_selected_event(0, 15).unwrap();
    let crate::app::worker::WorkerCommand::MutateEvent { session, .. } = app.dispatch(first) else {
        panic!("a key move must send an event change");
    };
    app.apply_update(crate::app::worker::WorkerUpdate::MutationSucceeded {
        session,
        effect: crate::app::worker::MutationEffect::Updated {
            event_id: event.id.clone(),
            before_interval: (event.start, event.end),
            after_interval: (
                event.start + SignedDuration::from_mins(15),
                event.end + SignedDuration::from_mins(15),
            ),
            recurrence_scope: None,
        },
    });
    assert!(app.move_selected_event(0, 15).is_none());
    // When the refresh fails, the worker sends this error and no snapshot.
    app.apply_update(crate::app::worker::WorkerUpdate::Error(
        "Event saved, but refreshing its range failed: offline".into(),
    ));
    assert!(app.move_selected_event(0, 15).is_some());
}
