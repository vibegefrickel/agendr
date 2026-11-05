use super::*;
use crate::{
    app::{
        Clock, Mode,
        test_support::{FIXED_DAY, app_on_fixed_day, app_with_mock_events},
        worker::{EventMutation, WorkerUpdate},
    },
    model::{AlarmMutation, EventSpan, EventTimeMutation},
};
use chrono::{Datelike, Timelike};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn pointer(x: u16, y: u16, action: PointerAction, button: Option<PointerButton>) -> PointerEvent {
    PointerEvent {
        position: Some(PointerPosition { x, y }),
        button,
        action,
    }
}

fn timed_drag_geometry(event_id: &str) -> CalendarHitGeometry {
    CalendarHitGeometry::Day(crate::hit_test::TimelineHitGeometry {
        day_columns: vec![crate::hit_test::CalendarDayColumn {
            date: Clock::System.today(),
            rect: crate::hit_test::ScreenRect::new(10, 10, 20, 10),
        }],
        all_day_area: None,
        timed_area: crate::hit_test::ScreenRect::new(10, 10, 20, 10),
        viewport: crate::layout::TimelineViewport {
            start_minute: 8 * 60,
            minutes_per_row: 60,
            rows: 10,
        },
        event_regions: vec![crate::hit_test::CalendarEventRegion {
            event_id: event_id.into(),
            rect: crate::hit_test::ScreenRect::new(10, 10, 20, 1),
        }],
    })
}

#[tokio::test]
async fn drag_session_previews_and_returns_a_timed_move_action_without_execution() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let origin = CalendarHitTarget::ExistingEvent {
        event_id: event.id.clone(),
    };
    assert!(app.start_drag_session(event.id.clone(), origin));
    assert_eq!(app.drag_session.state, DragState::Pressed);

    let target = CalendarHitTarget::TimedSlot {
        date: event.start.with_timezone(&ClockZone::Machine).date_naive(),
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
        }) if proposed_start.with_timezone(&ClockZone::Machine).hour() == 15
            && proposed_end - proposed_start == event.end - event.start
    ));

    let Some(UserAction::MoveEvent { event_id, target }) = app.drop_drag_session() else {
        panic!("a valid preview must produce, but not execute, a move action");
    };
    assert_eq!(event_id, event.id);
    let EventMoveTarget::Timed { start, end } = target else {
        panic!("timed event must keep a timed move target");
    };
    assert_eq!(start.with_timezone(&ClockZone::Machine).hour(), 15);
    assert_eq!(end - start, event.end - event.start);
    assert_eq!(app.drag_session.state, DragState::Dropped);
}

#[tokio::test]
async fn drag_session_can_cancel_and_rejects_invalid_or_stale_drops() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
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
        date: event.start.with_timezone(&ClockZone::Machine).date_naive(),
        minute: 15 * 60,
    }));
    app.snapshot.events.clear();
    assert!(app.drop_drag_session().is_none());
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Event no longer exists")
    );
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
    event.all_day_end_date_exclusive = Some(start + Duration::days(3));
    app.snapshot.events = vec![event];
    app.zoom = Zoom::Days(1);
    app.active_date = start;
    let event = app.snapshot.events[0].clone();
    assert!(app.start_drag_session(
        event.id.clone(),
        CalendarHitTarget::ExistingEvent { event_id: event.id },
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::AllDayRow {
        date: start + Duration::days(5),
    }));
    assert!(matches!(
        app.drag_preview(),
        Some(DragPreview::AllDay {
            proposed_start_date,
            proposed_end_date_exclusive,
            ..
        }) if proposed_start_date == start + Duration::days(5)
            && proposed_end_date_exclusive == start + Duration::days(8)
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
    assert_eq!(start_date, start + Duration::days(5));
    assert_eq!(end_date_exclusive, start + Duration::days(8));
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
    event.all_day_end_date_exclusive = Some(start + Duration::days(2));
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
        date: start + Duration::days(1),
    }));
    assert!(app.drag_preview().unwrap().moves_event());
}

fn primary(x: u16, y: u16, action: PointerAction) -> PointerEvent {
    pointer(x, y, action, Some(PointerButton::Primary))
}

#[tokio::test]
async fn a_click_on_a_writable_event_selects_it_and_shows_no_drop_error() {
    let (mut app, _) = app_with_mock_events().await;
    let geometry = timed_drag_geometry("mock-review");
    let _ =
        app.handle_pointer_with_hit_test(primary(12, 10, PointerAction::Press), Some(&geometry));
    let action =
        app.handle_pointer_with_hit_test(primary(12, 10, PointerAction::Release), Some(&geometry));
    assert!(action.is_none());
    assert!(app.visible_status().is_none());
    assert_eq!(app.drag_session.state, DragState::Idle);
}

#[tokio::test]
async fn a_drag_over_the_rows_of_the_event_itself_moves_it() {
    let (mut app, _) = app_with_mock_events().await;
    let mut geometry = timed_drag_geometry("mock-review");
    if let CalendarHitGeometry::Day(timeline) = &mut geometry {
        timeline.event_regions[0].rect = crate::hit_test::ScreenRect::new(10, 10, 20, 4);
    }
    let _ =
        app.handle_pointer_with_hit_test(primary(12, 10, PointerAction::Press), Some(&geometry));
    let action =
        app.handle_pointer_with_hit_test(primary(12, 11, PointerAction::Release), Some(&geometry));
    assert!(matches!(action, Some(UserAction::MoveEvent { .. })));
}

#[tokio::test]
async fn a_month_click_on_an_event_in_another_cell_makes_it_selectable() {
    let (mut app, _) = app_with_mock_events().await;
    app.zoom = Zoom::Month;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let date = event.start.with_timezone(&app.clock.zone()).date_naive();
    app.active_date = if date.day() > 1 {
        date - Duration::days(1)
    } else {
        date + Duration::days(1)
    };
    let rect = crate::hit_test::ScreenRect::new(10, 10, 20, 1);
    let geometry = CalendarHitGeometry::Month(crate::hit_test::MonthHitGeometry {
        cells: vec![crate::hit_test::CalendarMonthCell { date, rect }],
        event_regions: vec![crate::hit_test::CalendarEventRegion {
            event_id: event.id.clone(),
            rect,
        }],
    });
    let _ =
        app.handle_pointer_with_hit_test(primary(12, 10, PointerAction::Press), Some(&geometry));
    assert_eq!(app.active_date, date);
    assert_eq!(
        app.selected_event_ref().map(|found| &found.id),
        Some(&event.id)
    );
}

/// A two-hour event from 10:00 to 12:00 today, drawn on the rows 12 and 13.
async fn two_hour_event_app() -> (App, CalendarHitGeometry) {
    let (mut app, _) = app_with_mock_events().await;
    let day = Clock::System.today();
    let event = app
        .snapshot
        .events
        .iter_mut()
        .find(|event| event.id == "mock-review")
        .unwrap();
    event.start = crate::ui::test_support::fixture_local_time(day, "10:00");
    event.end = crate::ui::test_support::fixture_local_time(day, "12:00");
    app.zoom = Zoom::Days(1);
    app.active_date = day;
    let mut geometry = timed_drag_geometry("mock-review");
    if let CalendarHitGeometry::Day(timeline) = &mut geometry {
        timeline.event_regions[0].rect = crate::hit_test::ScreenRect::new(10, 12, 20, 2);
    }
    (app, geometry)
}

#[tokio::test]
async fn a_release_on_the_same_slot_is_a_click_even_after_jitter() {
    let (mut app, geometry) = two_hour_event_app().await;
    let _ =
        app.handle_pointer_with_hit_test(primary(12, 13, PointerAction::Press), Some(&geometry));
    let _ = app.handle_pointer_with_hit_test(primary(14, 13, PointerAction::Move), Some(&geometry));
    let action =
        app.handle_pointer_with_hit_test(primary(15, 13, PointerAction::Release), Some(&geometry));
    assert!(action.is_none());
    assert!(app.status().is_none());
    assert_eq!(app.drag_session, DragSession::default());
}

#[tokio::test]
async fn a_drop_keeps_the_grabbed_offset_inside_the_event() {
    let (mut app, geometry) = two_hour_event_app().await;
    // The press grabs the second hour of the event, at 11:00.
    let _ =
        app.handle_pointer_with_hit_test(primary(12, 13, PointerAction::Press), Some(&geometry));
    // Row 15 is 13:00. The event starts one hour earlier.
    let Some(UserAction::MoveEvent {
        target: EventMoveTarget::Timed { start, .. },
        ..
    }) = app.handle_pointer_with_hit_test(primary(12, 15, PointerAction::Release), Some(&geometry))
    else {
        panic!("a drag to another slot must produce a move intent");
    };
    assert_eq!(start.with_timezone(&ClockZone::Machine).hour(), 12);
}

#[tokio::test]
async fn a_drop_on_the_current_time_moves_nothing() {
    let (mut app, _) = two_hour_event_app().await;
    let origin = CalendarHitTarget::ExistingEvent {
        event_id: "mock-review".into(),
    };
    assert!(app.start_drag_session("mock-review".into(), origin));
    assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
        date: Clock::System.today(),
        minute: 10 * 60,
    }));
    assert!(app.drop_drag_session().is_none());
    assert!(app.status().is_none());
}

#[tokio::test]
async fn a_month_click_on_a_padding_cell_asks_for_the_new_range_on_the_release() {
    let (mut app, _) = app_with_mock_events().await;
    // October 31, 2026 is a padding cell in the November grid.
    let date = NaiveDate::from_ymd_opt(2026, 10, 31).unwrap();
    let event = app
        .snapshot
        .events
        .iter_mut()
        .find(|event| event.id == "mock-review")
        .unwrap();
    event.start = crate::ui::test_support::fixture_local_time(date, "10:00");
    event.end = crate::ui::test_support::fixture_local_time(date, "11:00");
    let id = event.id.clone();
    app.zoom = Zoom::Month;
    app.active_date = NaiveDate::from_ymd_opt(2026, 11, 15).unwrap();
    let rect = crate::hit_test::ScreenRect::new(10, 10, 20, 1);
    let geometry = CalendarHitGeometry::Month(crate::hit_test::MonthHitGeometry {
        cells: vec![crate::hit_test::CalendarMonthCell { date, rect }],
        event_regions: vec![crate::hit_test::CalendarEventRegion { event_id: id, rect }],
    });
    let range_before = app.view_range();
    let _ =
        app.handle_pointer_with_hit_test(primary(12, 10, PointerAction::Press), Some(&geometry));
    // The press keeps the grid under the pointer. Only the release of a click moves it.
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(2026, 11, 15).unwrap()
    );
    assert!(app.range_request_after_change(range_before).is_none());
    let _ =
        app.handle_pointer_with_hit_test(primary(12, 10, PointerAction::Release), Some(&geometry));
    assert_eq!(app.active_date, date);
    assert_eq!(app.selected_event_ref().unwrap().id, "mock-review");
    assert!(matches!(
        app.range_request_after_change(range_before),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert!(app.range_request_after_change(app.view_range()).is_none());
}

#[tokio::test]
async fn the_wheel_does_not_move_the_grid_behind_a_popup() {
    let (mut app, _) = app_with_mock_events().await;
    app.zoom = Zoom::Days(1);
    let before = app.timeline_start_minute;
    app.enter_modal(Modal::Help { scroll: 0 });
    let wheel = PointerEvent {
        position: None,
        button: None,
        action: PointerAction::Scroll {
            delta_x: 0,
            delta_y: 1,
        },
    };
    let _ = app.handle_pointer(wheel);
    assert_eq!(app.timeline_start_minute, before);
    app.close_all_modals();
    let _ = app.handle_pointer(wheel);
    assert_ne!(app.timeline_start_minute, before);
}

fn wheel(delta_y: i16) -> PointerEvent {
    PointerEvent {
        position: None,
        button: None,
        action: PointerAction::Scroll {
            delta_x: 0,
            delta_y,
        },
    }
}

#[tokio::test]
async fn the_wheel_scrolls_the_help_popup_by_the_key_step() {
    let (mut app, _) = app_with_mock_events().await;
    app.enter_modal(Modal::Help { scroll: 5 });
    let _ = app.handle_pointer(wheel(1));
    assert_eq!(app.help_scroll(), Some(6));
    let _ = app.handle_pointer(wheel(-1));
    let _ = app.handle_pointer(wheel(-1));
    assert_eq!(app.help_scroll(), Some(4));
}

#[tokio::test]
async fn the_wheel_scrolls_the_details_popup_and_stops_at_the_limit() {
    let (mut app, _) = app_with_mock_events().await;
    app.enter_modal(Modal::Details { scroll: 2 });
    app.limit_details_scroll(4);
    let _ = app.handle_pointer(wheel(1));
    assert_eq!(app.detail_scroll(), Some(3));
    let _ = app.handle_pointer(wheel(-1));
    assert_eq!(app.detail_scroll(), Some(2));
    for _ in 0..10 {
        let _ = app.handle_pointer(wheel(1));
    }
    assert_eq!(app.detail_scroll(), Some(4));
}

#[tokio::test]
async fn the_wheel_changes_nothing_in_other_popups() {
    let (mut app, _) = app_with_mock_events().await;
    app.zoom = Zoom::Days(1);
    app.enter_modal(Modal::Details { scroll: 3 });
    app.limit_details_scroll(9);
    app.enter_modal(Modal::DateJump(String::new()));
    let start = app.timeline_start_minute;
    let _ = app.handle_pointer(wheel(1));
    let _ = app.handle_pointer(wheel(-1));
    assert_eq!(app.detail_scroll(), Some(3));
    assert_eq!(app.timeline_start_minute, start);
}

#[tokio::test]
async fn pointer_press_move_release_only_produces_a_move_intent() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let snapshot = app.snapshot.events.clone();
    let geometry = timed_drag_geometry(&event.id);

    assert!(
        app.handle_pointer_with_hit_test(
            pointer(12, 10, PointerAction::Press, Some(PointerButton::Primary),),
            Some(&geometry),
        )
        .is_none()
    );
    assert_eq!(app.drag_session.state, DragState::Pressed);
    assert!(
        app.handle_pointer_with_hit_test(
            pointer(12, 17, PointerAction::Move, None),
            Some(&geometry),
        )
        .is_none()
    );
    assert_eq!(app.drag_session.state, DragState::Preview);

    let Some(UserAction::MoveEvent { event_id, target }) = app.handle_pointer_with_hit_test(
        pointer(12, 17, PointerAction::Release, Some(PointerButton::Primary)),
        Some(&geometry),
    ) else {
        panic!("pointer release must create, but not dispatch, a move intent");
    };
    assert_eq!(event_id, event.id);
    let EventMoveTarget::Timed { start, end } = target else {
        panic!("timed pointer target must preserve a timed move");
    };
    assert_eq!(start.with_timezone(&ClockZone::Machine).hour(), 15);
    assert_eq!(end - start, event.end - event.start);
    assert_eq!(app.snapshot.events, snapshot);
    assert_eq!(app.drag_session.state, DragState::Dropped);
}

#[tokio::test]
async fn pointer_drag_ignores_empty_presses_and_cancels_stale_or_all_day_sessions() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let geometry = timed_drag_geometry(&event.id);
    assert!(
        app.handle_pointer_with_hit_test(
            pointer(1, 1, PointerAction::Press, Some(PointerButton::Primary),),
            Some(&geometry),
        )
        .is_none()
    );
    assert_eq!(app.drag_session, DragSession::default());

    let _ = app.handle_pointer_with_hit_test(
        pointer(12, 10, PointerAction::Press, Some(PointerButton::Primary)),
        Some(&geometry),
    );
    app.snapshot.events.clear();
    let _ = app
        .handle_pointer_with_hit_test(pointer(12, 17, PointerAction::Move, None), Some(&geometry));
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Event no longer exists")
    );
    let _ = app.handle_pointer_with_hit_test(PointerEvent::cancel(), Some(&geometry));
    assert_eq!(app.drag_session, DragSession::default());

    let (mut app, _) = app_with_mock_events().await;
    let start = Clock::System.today();
    let mut all_day = app.snapshot.events[0].clone();
    all_day.id = "pointer-all-day".into();
    all_day.calendar_id = "personal".into();
    all_day.all_day = true;
    all_day.all_day_start_date = Some(start);
    all_day.all_day_end_date_exclusive = Some(start + Duration::days(2));
    all_day.recurrence.clear();
    all_day.has_recurrence = false;
    app.snapshot.events = vec![all_day.clone()];
    app.zoom = Zoom::Days(1);
    app.active_date = start;
    let geometry = CalendarHitGeometry::Day(crate::hit_test::TimelineHitGeometry {
        day_columns: vec![
            crate::hit_test::CalendarDayColumn {
                date: start,
                rect: crate::hit_test::ScreenRect::new(10, 2, 10, 10),
            },
            crate::hit_test::CalendarDayColumn {
                date: start + Duration::days(1),
                rect: crate::hit_test::ScreenRect::new(20, 2, 10, 10),
            },
        ],
        all_day_area: Some(crate::hit_test::ScreenRect::new(10, 4, 20, 1)),
        timed_area: crate::hit_test::ScreenRect::new(10, 5, 20, 7),
        viewport: crate::layout::TimelineViewport {
            start_minute: 8 * 60,
            minutes_per_row: 60,
            rows: 7,
        },
        event_regions: vec![crate::hit_test::CalendarEventRegion {
            event_id: all_day.id.clone(),
            rect: crate::hit_test::ScreenRect::new(10, 4, 5, 1),
        }],
    });
    let _ = app.handle_pointer_with_hit_test(
        pointer(12, 4, PointerAction::Press, Some(PointerButton::Primary)),
        Some(&geometry),
    );
    let Some(UserAction::MoveEvent {
        target:
            EventMoveTarget::AllDay {
                start_date,
                end_date_exclusive,
            },
        ..
    }) = app.handle_pointer_with_hit_test(
        pointer(20, 4, PointerAction::Release, Some(PointerButton::Primary)),
        Some(&geometry),
    )
    else {
        panic!("all-day pointer release must preserve a calendar-date move intent");
    };
    assert_eq!(start_date, start + Duration::days(1));
    assert_eq!(end_date_exclusive, start + Duration::days(3));
}

#[tokio::test]
async fn dispatched_pointer_timed_move_reuses_the_existing_update_workflow() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let snapshot = app.snapshot.events.clone();
    let geometry = timed_drag_geometry(&event.id);
    let _ = app.handle_pointer_with_hit_test(
        pointer(12, 10, PointerAction::Press, Some(PointerButton::Primary)),
        Some(&geometry),
    );
    let action = app
        .handle_pointer_with_hit_test(
            pointer(12, 17, PointerAction::Release, Some(PointerButton::Primary)),
            Some(&geometry),
        )
        .expect("valid pointer release must produce a move action");
    app.cancel_drag_session();
    let Some(AppCommand::Event(EventMutation::Update {
        event: draft,
        span,
        recurrence_scope: scope,
        alarms,
        time_mutation: mutation,
    })) = app.execute_action(action)
    else {
        panic!("pointer move must enter the existing update workflow");
    };
    assert_eq!(span, EventSpan::ThisEvent);
    assert_eq!(scope, None);
    assert_eq!(alarms, AlarmMutation::Preserve);
    assert_eq!(mutation, EventTimeMutation::ReplaceLegacy);
    assert_eq!(
        draft
            .time
            .as_timed_range()
            .map(|(start, _)| start.with_timezone(&ClockZone::Machine).hour()),
        Some(15)
    );
    assert_eq!(app.drag_session, DragSession::default());
    assert_eq!(app.snapshot.events, snapshot, "no optimistic pointer move");

    app.apply_update(WorkerUpdate::Error("simulated move failure".into()));
    assert_eq!(app.drag_session, DragSession::default());
    assert_eq!(app.snapshot.events, snapshot);
}

#[tokio::test]
async fn keyboard_and_pointer_moves_dispatch_the_same_typed_update() {
    let (mut keyboard, _) = app_with_mock_events().await;
    keyboard.config.event.move_step_minutes = 60;
    keyboard.selected_event = 1;
    let Some(AppCommand::Event(EventMutation::Update {
        event: keyboard_draft,
        span: keyboard_span,
        recurrence_scope: keyboard_scope,
        alarms: keyboard_alarms,
        time_mutation: keyboard_time_mutation,
    })) = keyboard.handle_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::ALT))
    else {
        panic!("keyboard move must enter the shared update workflow");
    };

    let (mut pointer_app, _) = app_with_mock_events().await;
    let event = pointer_app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let geometry = timed_drag_geometry(&event.id);
    let _ = pointer_app.handle_pointer_with_hit_test(
        pointer(12, 10, PointerAction::Press, Some(PointerButton::Primary)),
        Some(&geometry),
    );
    let action = pointer_app
        .handle_pointer_with_hit_test(
            pointer(12, 16, PointerAction::Release, Some(PointerButton::Primary)),
            Some(&geometry),
        )
        .expect("pointer release must produce the same 60-minute move intent");
    pointer_app.cancel_drag_session();
    let Some(AppCommand::Event(EventMutation::Update {
        event: pointer_draft,
        span: pointer_span,
        recurrence_scope: pointer_scope,
        alarms: pointer_alarms,
        time_mutation: pointer_time_mutation,
    })) = pointer_app.execute_action(action)
    else {
        panic!("pointer move must enter the shared update workflow");
    };

    assert_eq!(pointer_draft, keyboard_draft);
    assert_eq!(pointer_span, keyboard_span);
    assert_eq!(pointer_scope, keyboard_scope);
    assert_eq!(pointer_alarms, keyboard_alarms);
    assert_eq!(pointer_time_mutation, keyboard_time_mutation);
}

#[tokio::test]
async fn dispatched_pointer_all_day_and_recurring_moves_preserve_existing_safety() {
    let (mut app, _) = app_with_mock_events().await;
    let start = Clock::System.today();
    let mut all_day = app.snapshot.events[0].clone();
    all_day.id = "dispatch-all-day".into();
    all_day.calendar_id = "personal".into();
    all_day.all_day = true;
    all_day.all_day_start_date = Some(start);
    all_day.all_day_end_date_exclusive = Some(start + Duration::days(2));
    all_day.recurrence.clear();
    all_day.has_recurrence = false;
    app.snapshot.events = vec![all_day.clone()];
    app.zoom = Zoom::Days(1);
    app.active_date = start;
    let geometry = CalendarHitGeometry::Day(crate::hit_test::TimelineHitGeometry {
        day_columns: vec![
            crate::hit_test::CalendarDayColumn {
                date: start,
                rect: crate::hit_test::ScreenRect::new(10, 2, 10, 10),
            },
            crate::hit_test::CalendarDayColumn {
                date: start + Duration::days(1),
                rect: crate::hit_test::ScreenRect::new(20, 2, 10, 10),
            },
        ],
        all_day_area: Some(crate::hit_test::ScreenRect::new(10, 4, 20, 1)),
        timed_area: crate::hit_test::ScreenRect::new(10, 5, 20, 7),
        viewport: crate::layout::TimelineViewport {
            start_minute: 8 * 60,
            minutes_per_row: 60,
            rows: 7,
        },
        event_regions: vec![crate::hit_test::CalendarEventRegion {
            event_id: all_day.id.clone(),
            rect: crate::hit_test::ScreenRect::new(10, 4, 5, 1),
        }],
    });
    let _ = app.handle_pointer_with_hit_test(
        pointer(12, 4, PointerAction::Press, Some(PointerButton::Primary)),
        Some(&geometry),
    );
    let action = app
        .handle_pointer_with_hit_test(
            pointer(20, 4, PointerAction::Release, Some(PointerButton::Primary)),
            Some(&geometry),
        )
        .unwrap();
    app.cancel_drag_session();
    let Some(AppCommand::Event(EventMutation::Update {
        time_mutation:
            EventTimeMutation::ReplaceAllDay {
                start_date,
                end_date_exclusive,
            },
        ..
    })) = app.execute_action(action)
    else {
        panic!("all-day pointer move must use the existing typed update");
    };
    assert_eq!(start_date, start + Duration::days(1));
    assert_eq!(end_date_exclusive, start + Duration::days(3));

    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-standup")
        .unwrap()
        .clone();
    let geometry = timed_drag_geometry(&event.id);
    let _ = app.handle_pointer_with_hit_test(
        pointer(12, 10, PointerAction::Press, Some(PointerButton::Primary)),
        Some(&geometry),
    );
    let action = app
        .handle_pointer_with_hit_test(
            pointer(12, 17, PointerAction::Release, Some(PointerButton::Primary)),
            Some(&geometry),
        )
        .unwrap();
    app.cancel_drag_session();
    assert!(app.execute_action(action).is_none());
    assert_eq!(app.mode(), Mode::RecurringEditScope);
}

#[tokio::test]
async fn pointer_press_rejects_a_read_only_calendar_without_a_drag_session() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    app.snapshot
        .calendars
        .iter_mut()
        .find(|calendar| calendar.id == event.calendar_id)
        .unwrap()
        .is_writable = false;
    let geometry = timed_drag_geometry(&event.id);
    assert!(
        app.handle_pointer_with_hit_test(
            pointer(12, 10, PointerAction::Press, Some(PointerButton::Primary),),
            Some(&geometry),
        )
        .is_none()
    );
    // The press selects the event and shows no error.
    assert!(app.status().is_none());
    // A release on the press target is a click.
    let _ = app.handle_pointer_with_hit_test(
        pointer(13, 10, PointerAction::Release, Some(PointerButton::Primary)),
        Some(&geometry),
    );
    assert_eq!(app.drag_session, DragSession::default());
    assert!(app.status().is_none());
    // A drag away from the press target shows the error.
    let _ = app.handle_pointer_with_hit_test(
        pointer(12, 10, PointerAction::Press, Some(PointerButton::Primary)),
        Some(&geometry),
    );
    let released = app.handle_pointer_with_hit_test(
        pointer(12, 17, PointerAction::Release, Some(PointerButton::Primary)),
        Some(&geometry),
    );
    assert!(released.is_none());
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("This calendar is read-only")
    );
}

/// A Month app on a fixed Berlin clock. `mock-review` runs on Wed 21 Oct 2026 from 09:30 to
/// 10:45. The cells of 21, 23 and 26 Oct lie side by side, and the event fills a row of 21 Oct.
async fn timed_month_app(event_id: &str) -> (App, CalendarHitGeometry) {
    use chrono::TimeZone as _;
    let (mut app, _) = app_with_mock_events().await;
    let berlin = chrono_tz::Europe::Berlin;
    let start = berlin.with_ymd_and_hms(2026, 10, 21, 9, 30, 0).unwrap();
    app.clock = Clock::Fixed(start);
    app.zoom = Zoom::Month;
    app.active_date = start.date_naive();
    let event = app
        .snapshot
        .events
        .iter_mut()
        .find(|event| event.id == event_id)
        .unwrap();
    event.start = start.with_timezone(&Utc);
    event.end = event.start + Duration::minutes(75);
    let cell = |day: u32, x: u16| crate::hit_test::CalendarMonthCell {
        date: NaiveDate::from_ymd_opt(2026, 10, day).unwrap(),
        rect: crate::hit_test::ScreenRect::new(x, 10, 20, 3),
    };
    let geometry = CalendarHitGeometry::Month(crate::hit_test::MonthHitGeometry {
        cells: vec![cell(21, 10), cell(23, 30), cell(26, 50)],
        event_regions: vec![crate::hit_test::CalendarEventRegion {
            event_id: event_id.into(),
            rect: crate::hit_test::ScreenRect::new(10, 11, 20, 1),
        }],
    });
    (app, geometry)
}

/// Presses the event in the Month grid and releases the pointer at `x`.
fn month_drag_to(app: &mut App, geometry: &CalendarHitGeometry, x: u16) -> Option<UserAction> {
    let _ = app.handle_pointer_with_hit_test(primary(12, 11, PointerAction::Press), Some(geometry));
    let _ = app.handle_pointer_with_hit_test(primary(x, 12, PointerAction::Move), Some(geometry));
    app.handle_pointer_with_hit_test(primary(x, 12, PointerAction::Release), Some(geometry))
}

#[tokio::test]
async fn a_month_drop_moves_a_timed_event_to_the_cell_date_with_its_time_and_duration() {
    use chrono::TimeZone as _;
    let (mut app, geometry) = timed_month_app("mock-review").await;
    let berlin = chrono_tz::Europe::Berlin;
    let expected = berlin
        .with_ymd_and_hms(2026, 10, 23, 9, 30, 0)
        .unwrap()
        .with_timezone(&Utc);
    assert_eq!(
        month_drag_to(&mut app, &geometry, 32),
        Some(UserAction::MoveEvent {
            event_id: "mock-review".into(),
            target: EventMoveTarget::Timed {
                start: expected,
                end: expected + Duration::minutes(75),
            },
        })
    );
}

#[tokio::test]
async fn a_month_drop_across_a_dst_change_keeps_the_wall_clock_time() {
    use chrono::TimeZone as _;
    let (mut app, geometry) = timed_month_app("mock-review").await;
    let berlin = chrono_tz::Europe::Berlin;
    // Berlin leaves summer time on 25 Oct. Five days of 24 hours land at 08:30 on 26 Oct.
    let expected = berlin
        .with_ymd_and_hms(2026, 10, 26, 9, 30, 0)
        .unwrap()
        .with_timezone(&Utc);
    let Some(UserAction::MoveEvent {
        target: EventMoveTarget::Timed { start, end },
        ..
    }) = month_drag_to(&mut app, &geometry, 52)
    else {
        panic!("a timed Month drop must give a timed move");
    };
    assert_eq!(start, expected);
    assert_eq!(end - start, Duration::minutes(75));
}

#[tokio::test]
async fn a_month_release_on_the_start_cell_is_a_click() {
    let (mut app, geometry) = timed_month_app("mock-review").await;
    let _ =
        app.handle_pointer_with_hit_test(primary(12, 11, PointerAction::Press), Some(&geometry));
    let _ = app.handle_pointer_with_hit_test(primary(32, 12, PointerAction::Move), Some(&geometry));
    assert_eq!(app.drag_session.state, DragState::Preview);
    let _ = app.handle_pointer_with_hit_test(primary(14, 12, PointerAction::Move), Some(&geometry));
    let released =
        app.handle_pointer_with_hit_test(primary(14, 12, PointerAction::Release), Some(&geometry));
    assert_eq!(released, None);
    assert!(app.status().is_none());
    assert_eq!(app.drag_session, DragSession::default());
}

#[tokio::test]
async fn a_month_drop_of_a_read_only_timed_event_shows_the_read_only_error() {
    let (mut app, geometry) = timed_month_app("mock-review").await;
    let calendar_id = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .calendar_id
        .clone();
    app.snapshot
        .calendars
        .iter_mut()
        .find(|calendar| calendar.id == calendar_id)
        .unwrap()
        .is_writable = false;
    assert_eq!(month_drag_to(&mut app, &geometry, 32), None);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("This calendar is read-only")
    );
    assert_eq!(app.drag_session, DragSession::default());
}

#[tokio::test]
async fn a_month_drop_of_a_recurring_timed_event_asks_for_the_scope() {
    let (mut app, geometry) = timed_month_app("mock-standup").await;
    let action = month_drag_to(&mut app, &geometry, 32).expect("a Month drop gives a move");
    app.cancel_drag_session();
    assert!(app.execute_action(action).is_none());
    assert_eq!(app.mode(), Mode::RecurringEditScope);
}

/// A Month app whose `mock-review` spans 21 and 22 Oct 2026. The cells of 21, 22 and 24 Oct lie
/// side by side, and the event fills a row of 21 and of 22 Oct.
async fn two_day_month_app(all_day: bool) -> (App, CalendarHitGeometry) {
    use chrono::TimeZone as _;
    let (mut app, _) = timed_month_app("mock-review").await;
    let berlin = chrono_tz::Europe::Berlin;
    let event = app
        .snapshot
        .events
        .iter_mut()
        .find(|event| event.id == "mock-review")
        .unwrap();
    let first_day = NaiveDate::from_ymd_opt(2026, 10, 21).unwrap();
    if all_day {
        event.all_day = true;
        event.all_day_start_date = Some(first_day);
        event.all_day_end_date_exclusive = Some(first_day + Duration::days(2));
    } else {
        let start = berlin.with_ymd_and_hms(2026, 10, 21, 22, 0, 0).unwrap();
        event.start = start.with_timezone(&Utc);
        event.end = event.start + Duration::hours(4);
    }
    let cell = |day: u32, x: u16| crate::hit_test::CalendarMonthCell {
        date: NaiveDate::from_ymd_opt(2026, 10, day).unwrap(),
        rect: crate::hit_test::ScreenRect::new(x, 10, 20, 3),
    };
    let region = |x: u16| crate::hit_test::CalendarEventRegion {
        event_id: "mock-review".into(),
        rect: crate::hit_test::ScreenRect::new(x, 11, 20, 1),
    };
    let geometry = CalendarHitGeometry::Month(crate::hit_test::MonthHitGeometry {
        cells: vec![cell(21, 10), cell(22, 30), cell(24, 50)],
        event_regions: vec![region(10), region(30)],
    });
    (app, geometry)
}

/// Presses the event in the cell of 22 Oct and releases the pointer in the cell of 24 Oct.
fn month_drag_from_the_second_day(
    app: &mut App,
    geometry: &CalendarHitGeometry,
) -> Option<UserAction> {
    let _ = app.handle_pointer_with_hit_test(primary(32, 11, PointerAction::Press), Some(geometry));
    let _ = app.handle_pointer_with_hit_test(primary(52, 12, PointerAction::Move), Some(geometry));
    app.handle_pointer_with_hit_test(primary(52, 12, PointerAction::Release), Some(geometry))
}

#[tokio::test]
async fn a_month_drop_of_a_timed_event_keeps_the_grabbed_day() {
    use chrono::TimeZone as _;
    let (mut app, geometry) = two_day_month_app(false).await;
    let expected = chrono_tz::Europe::Berlin
        .with_ymd_and_hms(2026, 10, 23, 22, 0, 0)
        .unwrap()
        .with_timezone(&Utc);
    assert_eq!(
        month_drag_from_the_second_day(&mut app, &geometry),
        Some(UserAction::MoveEvent {
            event_id: "mock-review".into(),
            target: EventMoveTarget::Timed {
                start: expected,
                end: expected + Duration::hours(4),
            },
        })
    );
}

#[tokio::test]
async fn a_month_drop_of_an_all_day_event_keeps_the_grabbed_day() {
    let (mut app, geometry) = two_day_month_app(true).await;
    assert_eq!(
        month_drag_from_the_second_day(&mut app, &geometry),
        Some(UserAction::MoveEvent {
            event_id: "mock-review".into(),
            target: EventMoveTarget::AllDay {
                start_date: NaiveDate::from_ymd_opt(2026, 10, 23).unwrap(),
                end_date_exclusive: NaiveDate::from_ymd_opt(2026, 10, 25).unwrap(),
            },
        })
    );
}

fn status_text(app: &App) -> Option<&str> {
    app.status().map(|status| status.text.as_str())
}

fn existing_event(event_id: &str) -> CalendarHitTarget {
    CalendarHitTarget::ExistingEvent {
        event_id: event_id.into(),
    }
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
    let event = app
        .snapshot
        .events
        .iter_mut()
        .find(|event| event.id == "mock-review")
        .unwrap();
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
    // Berlin skips 02:00 to 03:00 on 29 Mar 2026.
    let gap = CalendarHitTarget::TimedSlot {
        date: NaiveDate::from_ymd_opt(2026, 3, 29).unwrap(),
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
        date: NaiveDate::MIN,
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
    let event = app
        .snapshot
        .events
        .iter_mut()
        .find(|event| event.id == "mock-review")
        .unwrap();
    event.all_day = true;
    event.all_day_start_date = Some(day);
    event.all_day_end_date_exclusive = Some(day + Duration::days(1));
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
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    assert!(app.start_drag_session(event.id.clone(), existing_event(&event.id)));
    assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
        date: event.start.with_timezone(&app.clock.zone()).date_naive(),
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

#[tokio::test]
async fn a_move_or_release_without_geometry_keeps_or_ends_the_session() {
    let mut app = app_on_fixed_day().await;
    assert!(app.start_drag_session("mock-review".into(), existing_event("mock-review")));
    let moved = app.handle_pointer(primary(12, 10, PointerAction::Move));
    assert!(moved.is_none());
    assert_eq!(app.drag_session.state, DragState::Pressed);
    assert!(app.drag_session.current_target.is_none());
    assert!(app.status().is_none());

    let released = app.handle_pointer(primary(12, 10, PointerAction::Release));
    assert!(released.is_none());
    assert_eq!(app.drag_session, DragSession::default());
    assert_eq!(
        status_text(&app),
        Some("Drop target cannot move this event")
    );
}

#[tokio::test]
async fn a_month_press_on_an_unknown_event_restores_the_active_date() {
    let (mut app, mut geometry) = timed_month_app("mock-review").await;
    let before = app.active_date;
    let selected_before = app.selected_event;
    if let CalendarHitGeometry::Month(month) = &mut geometry {
        month.event_regions[0].event_id = "ghost".into();
        month.event_regions[0].rect = crate::hit_test::ScreenRect::new(30, 11, 20, 1);
    }
    let action =
        app.handle_pointer_with_hit_test(primary(32, 11, PointerAction::Press), Some(&geometry));
    assert!(action.is_none());
    assert_eq!(app.active_date, before);
    assert_eq!(app.selected_event, selected_before);
    assert_eq!(app.drag_session.event_id.as_deref(), Some("ghost"));
    assert_eq!(app.drag_session.state, DragState::Pressed);
    assert_eq!(
        app.drag_session.press_target,
        Some(CalendarHitTarget::EmptyCalendarCell {
            date: NaiveDate::from_ymd_opt(2026, 10, 23).unwrap(),
        })
    );
    assert_eq!(app.drag_session.grab_offset_days, 0);
}

#[tokio::test]
async fn the_grab_offsets_are_zero_when_the_press_cannot_be_measured() {
    let (app, _) = timed_month_app("mock-review").await;
    let slot = |minute| CalendarHitTarget::TimedSlot {
        date: NaiveDate::from_ymd_opt(2026, 10, 21).unwrap(),
        minute,
    };
    // The slot lies 30 minutes after the start, so a found event gives 30.
    assert_eq!(app.grab_offset_minutes("mock-review", &slot(10 * 60)), 30);
    assert_eq!(app.grab_offset_minutes("ghost", &slot(10 * 60)), 0);
    // A minute past the end of the day has no time.
    assert_eq!(app.grab_offset_minutes("mock-review", &slot(24 * 60)), 0);

    let mut all_day_app = app;
    all_day_app
        .snapshot
        .events
        .iter_mut()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .all_day = true;
    assert_eq!(
        all_day_app.grab_offset_minutes("mock-review", &slot(10 * 60)),
        0
    );

    let (month_app, _) = two_day_month_app(false).await;
    let second_day = CalendarHitTarget::EmptyCalendarCell {
        date: NaiveDate::from_ymd_opt(2026, 10, 22).unwrap(),
    };
    assert_eq!(month_app.grab_offset_days("mock-review", &second_day), 1);
    assert_eq!(month_app.grab_offset_days("ghost", &second_day), 0);
}

#[tokio::test]
async fn the_wheel_scrolls_the_timeline_in_both_directions() {
    let mut app = app_on_fixed_day().await;
    app.zoom = Zoom::Days(1);
    app.timeline_start_minute = 6 * 60;
    let _ = app.handle_pointer(wheel(1));
    assert_eq!(app.timeline_start_minute, 7 * 60);
    let _ = app.handle_pointer(wheel(-1));
    let _ = app.handle_pointer(wheel(-1));
    assert_eq!(app.timeline_start_minute, 5 * 60);
}

#[tokio::test]
async fn the_wheel_moves_the_selection_in_the_agenda_and_ignores_a_zero_step() {
    let mut app = app_on_fixed_day().await;
    app.zoom = Zoom::Agenda;
    assert!(app.visible_events().len() > 2);
    app.selected_event = 1;
    let _ = app.handle_pointer(wheel(1));
    assert_eq!(app.selected_event, 2);
    let _ = app.handle_pointer(wheel(-1));
    assert_eq!(app.selected_event, 1);
    let _ = app.handle_pointer(wheel(-1));
    assert_eq!(app.selected_event, 0);
    let _ = app.handle_pointer(wheel(0));
    assert_eq!(app.selected_event, 0);

    app.zoom = Zoom::Days(1);
    app.timeline_start_minute = 6 * 60;
    let _ = app.handle_pointer(wheel(0));
    let _ = app.handle_pointer(pointer(1, 1, PointerAction::Move, None));
    assert_eq!(app.timeline_start_minute, 6 * 60);
    assert_eq!(app.selected_event, 0);
}

#[tokio::test]
async fn a_popup_ignores_a_zero_wheel_step_and_a_pointer_move() {
    let mut app = app_on_fixed_day().await;
    app.enter_modal(Modal::Help { scroll: 5 });
    let _ = app.handle_pointer(wheel(0));
    let _ = app.handle_pointer(pointer(1, 1, PointerAction::Move, None));
    assert_eq!(app.help_scroll(), Some(5));
}
