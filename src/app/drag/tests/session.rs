use super::*;
use jiff::tz::TimeZone;

#[tokio::test]
async fn drag_session_previews_and_returns_a_timed_move_action_without_execution() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let origin = CalendarHitTarget::ExistingEvent {
        event_id: event.id.clone(),
    };
    assert!(app.start_drag_session(event.id.clone(), origin));
    assert_eq!(app.drag_session.state, DragState::Pressed);

    let target = CalendarHitTarget::TimedSlot {
        date: event.start.to_zoned_datetime(TimeZone::system()).date(),
        minute: 15 * 60,
    };
    assert!(app.update_drag_preview(target));
    assert_eq!(app.drag_session.state, DragState::Preview);
    assert!(matches!(
        app.drag_preview(),
        Some(DragPreview::Timed {
            proposed_start,
            proposed_end,
            ..
        }) if proposed_start.to_zoned_datetime(TimeZone::system()).hour() == 15
            && proposed_end - proposed_start == event.end - event.start
    ));

    let Some(UserAction::MoveEvent { event_id, target }) = app.drop_drag_session() else {
        panic!("a valid preview must produce, but not execute, a move action");
    };
    assert_eq!(event_id, event.id);
    let EventMoveTarget::Timed { start, end } = target else {
        panic!("timed event must keep a timed move target");
    };
    assert_eq!(start.to_zoned_datetime(TimeZone::system()).hour(), 15);
    assert_eq!(end - start, event.end - event.start);
    assert_eq!(app.drag_session.state, DragState::Dropped);
}

#[tokio::test]
async fn drag_session_can_cancel_and_rejects_invalid_or_stale_drops() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    assert!(app.start_drag_session(
        event.id.clone(),
        CalendarHitTarget::ExistingEvent {
            event_id: event.id.clone(),
        },
    ));
    assert!(!app.update_drag_preview(CalendarHitTarget::OutsideCalendar));
    assert_eq!(app.drag_session.state, DragState::Dragging);
    assert!(app.drop_drag_session().is_none());

    app.cancel_drag_session();
    assert_eq!(app.drag_session, DragSession::default());

    assert!(app.start_drag_session(
        event.id.clone(),
        CalendarHitTarget::ExistingEvent {
            event_id: event.id.clone(),
        },
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
        date: event.start.to_zoned_datetime(TimeZone::system()).date(),
        minute: 15 * 60,
    }));
    app.snapshot.events.clear();
    assert!(app.drop_drag_session().is_none());
    assert_eq!(status_text(&app), Some("Event no longer exists"));
}

#[tokio::test]
async fn drag_session_all_day_preview_uses_calendar_dates_without_instants() {
    let (mut app, _) = app_with_mock_events().await;
    let start = Clock::System.today();
    let mut event = app.snapshot.events[0].clone();
    event.id = "drag-all-day".into();
    event.calendar_id = "personal".into();
    event.all_day = true;
    event.all_day_start_date = Some(start);
    event.all_day_end_date_exclusive = Some(start + SignedDuration::from_hours(3 * 24));
    app.snapshot.events = vec![event];
    app.zoom = Zoom::Days(1);
    app.active_date = start;
    let event = app.snapshot.events[0].clone();
    assert!(app.start_drag_session(
        event.id.clone(),
        CalendarHitTarget::ExistingEvent { event_id: event.id },
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::AllDayRow {
        date: start + SignedDuration::from_hours(5 * 24),
    }));
    assert!(matches!(
        app.drag_preview(),
        Some(DragPreview::AllDay {
            proposed_start_date,
            proposed_end_date_exclusive,
            ..
        }) if proposed_start_date == start + SignedDuration::from_hours(5 * 24)
            && proposed_end_date_exclusive == start + SignedDuration::from_hours(8 * 24)
    ));

    let Some(UserAction::MoveEvent {
        target:
            EventMoveTarget::AllDay {
                start_date,
                end_date_exclusive,
            },
        ..
    }) = app.drop_drag_session()
    else {
        panic!("trusted all-day preview must produce a calendar-date intent");
    };
    assert_eq!(start_date, start + SignedDuration::from_hours(5 * 24));
    assert_eq!(
        end_date_exclusive,
        start + SignedDuration::from_hours(8 * 24)
    );
}

#[tokio::test]
async fn a_preview_at_the_start_does_not_move_the_event() {
    let (mut app, _) = app_with_mock_events().await;
    let start = Clock::System.today();
    let mut event = app.snapshot.events[0].clone();
    event.id = "drag-all-day".into();
    event.calendar_id = "personal".into();
    event.all_day = true;
    event.all_day_start_date = Some(start);
    event.all_day_end_date_exclusive = Some(start + SignedDuration::from_hours(2 * 24));
    app.snapshot.events = vec![event];
    app.zoom = Zoom::Days(1);
    app.active_date = start;
    assert!(app.start_drag_session(
        "drag-all-day".into(),
        CalendarHitTarget::ExistingEvent {
            event_id: "drag-all-day".into(),
        },
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::AllDayRow { date: start }));
    let preview = app.drag_preview().unwrap();
    assert!(!preview.moves_event());
    assert_eq!(preview.title(), app.snapshot.events[0].title);
    assert!(app.update_drag_preview(CalendarHitTarget::AllDayRow {
        date: start + SignedDuration::from_hours(24),
    }));
    assert!(app.drag_preview().unwrap().moves_event());
}

#[tokio::test]
async fn a_drag_cannot_start_on_another_target_or_another_event() {
    let mut app = app_on_fixed_day().await;
    assert!(!app.start_drag_session("mock-review".into(), CalendarHitTarget::OutsideCalendar));
    assert_eq!(
        status_text(&app),
        Some("Drag must start on the selected event")
    );
    assert_eq!(app.drag_session, DragSession::default());

    app.clear_status();
    assert!(!app.start_drag_session("mock-review".into(), existing_event("mock-other")));
    assert_eq!(
        status_text(&app),
        Some("Drag must start on the selected event")
    );
    assert_eq!(app.drag_session, DragSession::default());
}

#[tokio::test]
async fn a_preview_or_a_drop_without_a_session_shows_the_session_error() {
    let mut app = app_on_fixed_day().await;
    let target = CalendarHitTarget::TimedSlot {
        date: FIXED_DAY,
        minute: 15 * 60,
    };
    assert!(!app.update_drag_preview(target));
    assert_eq!(status_text(&app), Some("No active drag session"));
    assert_eq!(app.drag_session, DragSession::default());

    app.clear_status();
    assert!(app.drop_drag_session().is_none());
    assert_eq!(status_text(&app), Some("No active drag session"));
    assert_eq!(app.drag_session, DragSession::default());
}

#[tokio::test]
async fn a_drop_before_any_preview_shows_the_target_error_and_keeps_the_session() {
    let mut app = app_on_fixed_day().await;
    assert!(app.start_drag_session("mock-review".into(), existing_event("mock-review")));
    assert!(app.drop_drag_session().is_none());
    assert_eq!(
        status_text(&app),
        Some("Drop target cannot move this event")
    );
    assert_eq!(app.drag_session.state, DragState::Pressed);
    assert!(app.drag_session.current_target.is_none());
}

#[tokio::test]
async fn a_legacy_all_day_event_cannot_start_a_drag() {
    let mut app = app_on_fixed_day().await;
    let event = snapshot_event_mut(&mut app, "mock-review");
    event.all_day = true;
    event.all_day_start_date = None;
    event.all_day_end_date_exclusive = None;
    assert!(!app.start_drag_session("mock-review".into(), existing_event("mock-review")));
    assert_eq!(
        status_text(&app),
        Some("Legacy all-day events must be refreshed before moving")
    );
    assert_eq!(app.drag_session, DragSession::default());
}

#[tokio::test]
async fn a_drop_in_a_daylight_saving_gap_shows_the_local_time_error() {
    let (mut app, _) = timed_month_app("mock-review").await;
    assert!(app.start_drag_session("mock-review".into(), existing_event("mock-review")));
    // Berlin skips 02:00 to 03:00 on 29 March 2026.
    let gap = CalendarHitTarget::TimedSlot {
        date: date(2026, 3, 29),
        minute: 2 * 60 + 30,
    };
    assert!(!app.update_drag_preview(gap));
    assert_eq!(app.drag_session.state, DragState::Dragging);
    assert!(app.drop_drag_session().is_none());
    assert_eq!(
        status_text(&app),
        Some("Drop time is ambiguous or invalid in the local time zone")
    );
}

#[tokio::test]
async fn a_drop_before_the_first_representable_date_shows_the_range_error() {
    let (mut app, _) = timed_month_app("mock-review").await;
    assert!(app.start_drag_session("mock-review".into(), existing_event("mock-review")));
    app.drag_session.grab_offset_minutes = 30;
    let first = CalendarHitTarget::TimedSlot {
        date: Date::MIN,
        minute: 0,
    };
    assert!(!app.update_drag_preview(first));
    assert!(app.drop_drag_session().is_none());
    assert_eq!(status_text(&app), Some("Drop target is out of range"));
}

#[tokio::test]
async fn an_all_day_event_rejects_a_timed_slot_as_a_target() {
    let mut app = app_on_fixed_day().await;
    let day = FIXED_DAY;
    let event = snapshot_event_mut(&mut app, "mock-review");
    event.all_day = true;
    event.all_day_start_date = Some(day);
    event.all_day_end_date_exclusive = Some(day + 1.day());
    assert!(app.start_drag_session("mock-review".into(), existing_event("mock-review")));
    let slot = CalendarHitTarget::TimedSlot {
        date: day,
        minute: 9 * 60,
    };
    assert!(!app.update_drag_preview(slot.clone()));
    assert_eq!(app.drag_session.state, DragState::Dragging);
    assert_eq!(app.drag_session.current_target, Some(slot));
    assert!(app.drag_preview().is_none());
    assert!(app.drop_drag_session().is_none());
    assert_eq!(
        status_text(&app),
        Some("Drop target cannot move this event")
    );
}

#[tokio::test]
async fn the_preview_disappears_when_the_calendar_turns_read_only() {
    let mut app = app_on_fixed_day().await;
    let event = snapshot_event(&app, "mock-review");
    assert!(app.start_drag_session(event.id.clone(), existing_event(&event.id)));
    assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
        date: event.start.to_zoned_datetime(app.clock.zone()).date(),
        minute: 15 * 60,
    }));
    assert!(app.drag_preview().is_some());
    app.snapshot
        .calendars
        .iter_mut()
        .find(|calendar| calendar.id == event.calendar_id)
        .unwrap()
        .is_writable = false;
    assert!(app.drag_preview().is_none());
}
