use super::*;

#[tokio::test]
async fn a_month_click_on_an_event_in_another_cell_makes_it_selectable() {
    let (mut app, _) = app_with_mock_events().await;
    app.zoom = Zoom::Month;
    let event = snapshot_event(&app, "mock-review");
    let date = event.start.to_zoned_datetime(app.clock.zone()).date();
    app.active_date = if date.day() > 1 {
        date - 1.day()
    } else {
        date + 1.day()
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

#[tokio::test]
async fn a_month_click_on_a_padding_cell_asks_for_the_new_range_on_the_release() {
    let (mut app, _) = app_with_mock_events().await;
    // October 31, 2026 is a padding cell in the November grid.
    let date = date(2026, 10, 31);
    let event = snapshot_event_mut(&mut app, "mock-review");
    event.start = crate::ui::test_support::fixture_local_time(date, "10:00");
    event.end = crate::ui::test_support::fixture_local_time(date, "11:00");
    let id = event.id.clone();
    app.zoom = Zoom::Month;
    app.active_date = jiff::civil::date(2026, 11, 15);
    let rect = crate::hit_test::ScreenRect::new(10, 10, 20, 1);
    let geometry = CalendarHitGeometry::Month(crate::hit_test::MonthHitGeometry {
        cells: vec![crate::hit_test::CalendarMonthCell { date, rect }],
        event_regions: vec![crate::hit_test::CalendarEventRegion { event_id: id, rect }],
    });
    let range_before = app.view_range();
    let _ =
        app.handle_pointer_with_hit_test(primary(12, 10, PointerAction::Press), Some(&geometry));
    // The press keeps the grid under the pointer. Only the release of a click moves it.
    assert_eq!(app.active_date, jiff::civil::date(2026, 11, 15));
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

/// Presses the event in the Month grid and releases the pointer at `x`.
fn month_drag_to(app: &mut App, geometry: &CalendarHitGeometry, x: u16) -> Option<UserAction> {
    let _ = app.handle_pointer_with_hit_test(primary(12, 11, PointerAction::Press), Some(geometry));
    let _ = app.handle_pointer_with_hit_test(primary(x, 12, PointerAction::Move), Some(geometry));
    app.handle_pointer_with_hit_test(primary(x, 12, PointerAction::Release), Some(geometry))
}

#[tokio::test]
async fn a_month_drop_moves_a_timed_event_to_the_cell_date_with_its_time_and_duration() {
    let (mut app, geometry) = timed_month_app("mock-review").await;
    let berlin = berlin();
    let expected = zoned(&berlin, date(2026, 10, 23).at(9, 30, 0, 0)).timestamp();
    assert_eq!(
        month_drag_to(&mut app, &geometry, 32),
        Some(UserAction::MoveEvent {
            event_id: "mock-review".into(),
            target: EventMoveTarget::Timed {
                start: expected,
                end: expected + SignedDuration::from_mins(75),
            },
        })
    );
}

#[tokio::test]
async fn a_month_drop_across_a_dst_change_keeps_the_wall_clock_time() {
    let (mut app, geometry) = timed_month_app("mock-review").await;
    let berlin = berlin();
    // Berlin leaves summer time on 25 October. Five days of 24 hours land at 08:30 on 26 October.
    let expected = zoned(&berlin, date(2026, 10, 26).at(9, 30, 0, 0)).timestamp();
    let Some(UserAction::MoveEvent {
        target: EventMoveTarget::Timed { start, end },
        ..
    }) = month_drag_to(&mut app, &geometry, 52)
    else {
        panic!("a timed Month drop must give a timed move");
    };
    assert_eq!(start, expected);
    assert_eq!(end - start, SignedDuration::from_mins(75));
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
    assert_eq!(status_text(&app), Some("This calendar is read-only"));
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

/// Presses the event in the cell of 22 October and releases the pointer in the cell of 24
/// October.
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
    let (mut app, geometry) = two_day_month_app(false).await;
    let expected = zoned(&berlin(), date(2026, 10, 23).at(22, 0, 0, 0)).timestamp();
    assert_eq!(
        month_drag_from_the_second_day(&mut app, &geometry),
        Some(UserAction::MoveEvent {
            event_id: "mock-review".into(),
            target: EventMoveTarget::Timed {
                start: expected,
                end: expected + SignedDuration::from_hours(4),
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
                start_date: date(2026, 10, 23),
                end_date_exclusive: date(2026, 10, 25),
            },
        })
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
            date: date(2026, 10, 23),
        })
    );
    assert_eq!(app.drag_session.grab_offset_days, 0);
}

#[tokio::test]
async fn a_month_click_on_a_padding_cell_clears_the_selection_of_a_removed_event() {
    let (mut app, _) = app_with_mock_events().await;
    // October 31, 2026 is a padding cell in the November grid.
    let date = date(2026, 10, 31);
    let event = snapshot_event_mut(&mut app, "mock-review");
    event.start = crate::ui::test_support::fixture_local_time(date, "10:00");
    event.end = crate::ui::test_support::fixture_local_time(date, "11:00");
    let id = event.id.clone();
    app.zoom = Zoom::Month;
    app.active_date = jiff::civil::date(2026, 11, 15);
    let rect = crate::hit_test::ScreenRect::new(10, 10, 20, 1);
    let geometry = CalendarHitGeometry::Month(crate::hit_test::MonthHitGeometry {
        cells: vec![crate::hit_test::CalendarMonthCell { date, rect }],
        event_regions: vec![crate::hit_test::CalendarEventRegion {
            event_id: id.clone(),
            rect,
        }],
    });
    let _ =
        app.handle_pointer_with_hit_test(primary(12, 10, PointerAction::Press), Some(&geometry));
    // A refresh drops the event between the press and the release.
    app.snapshot.events.retain(|event| event.id != id);
    let _ =
        app.handle_pointer_with_hit_test(primary(12, 10, PointerAction::Release), Some(&geometry));
    assert_eq!(app.active_date, date);
    assert_eq!(app.selected_event, usize::MAX);
    assert_eq!(app.drag_session, DragSession::default());
}
