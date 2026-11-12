use super::*;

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

/// A two-hour event from 10:00 to 12:00 today, drawn on the rows 12 and 13.
async fn two_hour_event_app() -> (App, CalendarHitGeometry) {
    let (mut app, _) = app_with_mock_events().await;
    let day = Clock::System.today();
    let event = snapshot_event_mut(&mut app, "mock-review");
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
async fn pointer_press_move_release_only_produces_a_move_intent() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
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
    let event = snapshot_event(&app, "mock-review");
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
    assert_eq!(status_text(&app), Some("Event no longer exists"));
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
async fn pointer_press_rejects_a_read_only_calendar_without_a_drag_session() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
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
    assert_eq!(status_text(&app), Some("This calendar is read-only"));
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
async fn an_all_day_lane_drop_keeps_the_grabbed_day_of_a_three_day_event() {
    let (mut app, _) = timed_month_app("mock-review").await;
    app.zoom = Zoom::Days(7);
    let first_day = NaiveDate::from_ymd_opt(2026, 10, 21).unwrap();
    let event = snapshot_event_mut(&mut app, "mock-review");
    event.all_day = true;
    event.all_day_start_date = Some(first_day);
    event.all_day_end_date_exclusive = Some(first_day + Duration::days(3));
    // Four columns of 20 cells for 21 to 24 October. The event fills the lane of 21 to 23 October.
    let columns = (0..4u16)
        .map(|index| crate::hit_test::CalendarDayColumn {
            date: first_day + Duration::days(i64::from(index)),
            rect: crate::hit_test::ScreenRect::new(10 + index * 20, 10, 20, 10),
        })
        .collect();
    let geometry = CalendarHitGeometry::Week(crate::hit_test::TimelineHitGeometry {
        day_columns: columns,
        all_day_area: Some(crate::hit_test::ScreenRect::new(10, 10, 80, 1)),
        timed_area: crate::hit_test::ScreenRect::new(10, 11, 80, 9),
        viewport: crate::layout::TimelineViewport {
            start_minute: 8 * 60,
            minutes_per_row: 60,
            rows: 9,
        },
        event_regions: vec![crate::hit_test::CalendarEventRegion {
            event_id: "mock-review".into(),
            rect: crate::hit_test::ScreenRect::new(10, 10, 60, 1),
        }],
    });
    // Press on 23 October, the last day. Release on 24 October, one day to the right.
    let _ =
        app.handle_pointer_with_hit_test(primary(52, 10, PointerAction::Press), Some(&geometry));
    let _ = app.handle_pointer_with_hit_test(primary(72, 10, PointerAction::Move), Some(&geometry));
    let action =
        app.handle_pointer_with_hit_test(primary(72, 10, PointerAction::Release), Some(&geometry));
    assert_eq!(
        action,
        Some(UserAction::MoveEvent {
            event_id: "mock-review".into(),
            target: EventMoveTarget::AllDay {
                start_date: NaiveDate::from_ymd_opt(2026, 10, 22).unwrap(),
                end_date_exclusive: NaiveDate::from_ymd_opt(2026, 10, 25).unwrap(),
            },
        })
    );
}

/// One week grid of the Fortnight: four columns from `first_day`, the all-day lane on row `top`.
fn fortnight_grid(
    first_day: NaiveDate,
    top: u16,
    event_id: Option<&str>,
) -> crate::hit_test::TimelineHitGeometry {
    crate::hit_test::TimelineHitGeometry {
        day_columns: (0..4u16)
            .map(|index| crate::hit_test::CalendarDayColumn {
                date: first_day + Duration::days(i64::from(index)),
                rect: crate::hit_test::ScreenRect::new(10 + index * 20, top, 20, 5),
            })
            .collect(),
        all_day_area: Some(crate::hit_test::ScreenRect::new(10, top, 80, 1)),
        timed_area: crate::hit_test::ScreenRect::new(10, top + 1, 80, 4),
        viewport: crate::layout::TimelineViewport {
            start_minute: 8 * 60,
            minutes_per_row: 60,
            rows: 4,
        },
        event_regions: event_id
            .map(|id| crate::hit_test::CalendarEventRegion {
                event_id: id.into(),
                rect: crate::hit_test::ScreenRect::new(10, top, 60, 1),
            })
            .into_iter()
            .collect(),
    }
}

#[tokio::test]
async fn a_fortnight_lane_drop_in_the_lower_grid_keeps_the_grabbed_day() {
    let (mut app, _) = timed_month_app("mock-review").await;
    app.zoom = Zoom::Fortnight;
    let first_day = NaiveDate::from_ymd_opt(2026, 10, 21).unwrap();
    let event = snapshot_event_mut(&mut app, "mock-review");
    event.all_day = true;
    event.all_day_start_date = Some(first_day);
    event.all_day_end_date_exclusive = Some(first_day + Duration::days(3));
    // The upper grid shows 14 to 17 October. The lower grid shows 21 to 24 October.
    let geometry = CalendarHitGeometry::Fortnight(vec![
        fortnight_grid(first_day - Duration::days(7), 10, None),
        fortnight_grid(first_day, 20, Some("mock-review")),
    ]);
    // Press on 23 October in the lower lane. Release on 24 October.
    let _ =
        app.handle_pointer_with_hit_test(primary(52, 20, PointerAction::Press), Some(&geometry));
    let _ = app.handle_pointer_with_hit_test(primary(72, 20, PointerAction::Move), Some(&geometry));
    let action =
        app.handle_pointer_with_hit_test(primary(72, 20, PointerAction::Release), Some(&geometry));
    assert_eq!(
        action,
        Some(UserAction::MoveEvent {
            event_id: "mock-review".into(),
            target: EventMoveTarget::AllDay {
                start_date: NaiveDate::from_ymd_opt(2026, 10, 22).unwrap(),
                end_date_exclusive: NaiveDate::from_ymd_opt(2026, 10, 25).unwrap(),
            },
        })
    );
}
