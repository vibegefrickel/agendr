use super::*;

#[tokio::test]
async fn dispatched_pointer_timed_move_reuses_the_existing_update_workflow() {
    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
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
            .map(|(start, _)| start.to_zoned_datetime(app.clock.zone()).hour()),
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
    keyboard.selected_event = 1;
    let Some(AppCommand::Event(EventMutation::Update {
        event: keyboard_draft,
        span: keyboard_span,
        recurrence_scope: keyboard_scope,
        alarms: keyboard_alarms,
        time_mutation: keyboard_time_mutation,
    })) = keyboard.handle_key(KeyEvent::new(KeyCode::Char('J'), KeyModifiers::NONE))
    else {
        panic!("keyboard move must enter the shared update workflow");
    };

    let (mut pointer_app, _) = app_with_mock_events().await;
    let event = snapshot_event(&pointer_app, "mock-review");
    let mut geometry = timed_drag_geometry(&event.id);
    // The press row is the event start at 13:00. One row below is one keyboard step later.
    if let CalendarHitGeometry::Day(day) = &mut geometry {
        day.viewport.start_minute = 13 * 60;
        day.viewport.minutes_per_row = crate::config::MOVE_STEP_MINUTES;
    }
    let _ = pointer_app.handle_pointer_with_hit_test(
        pointer(12, 10, PointerAction::Press, Some(PointerButton::Primary)),
        Some(&geometry),
    );
    let action = pointer_app
        .handle_pointer_with_hit_test(
            pointer(12, 11, PointerAction::Release, Some(PointerButton::Primary)),
            Some(&geometry),
        )
        .expect("pointer release must produce the same one-step move intent");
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
    let start = FIXED_DAY;
    let mut all_day = app.snapshot.events[0].clone();
    all_day.id = "dispatch-all-day".into();
    all_day.calendar_id = "personal".into();
    all_day.all_day = true;
    all_day.all_day_start_date = Some(start);
    all_day.all_day_end_date_exclusive = Some(start + SignedDuration::from_hours(2 * 24));
    all_day.recurrence.clear();
    all_day.has_recurrence = false;
    app.snapshot.events = vec![all_day.clone()];
    app.zoom = Zoom::Days(1);
    app.active_date = start;
    let geometry = CalendarHitGeometry::Day(crate::hit_test::TimelineHitGeometry {
        day_columns: vec![
            crate::hit_test::CalendarDayColumn {
                date: start,
                rect: ratatui::layout::Rect::new(10, 2, 10, 10),
            },
            crate::hit_test::CalendarDayColumn {
                date: start + SignedDuration::from_hours(24),
                rect: ratatui::layout::Rect::new(20, 2, 10, 10),
            },
        ],
        all_day_area: Some(ratatui::layout::Rect::new(10, 4, 20, 1)),
        timed_area: ratatui::layout::Rect::new(10, 5, 20, 7),
        viewport: crate::layout::TimelineViewport {
            start_minute: 8 * 60,
            minutes_per_row: 60,
            rows: 7,
        },
        event_regions: vec![crate::hit_test::CalendarEventRegion {
            event_id: all_day.id.clone(),
            rect: ratatui::layout::Rect::new(10, 4, 5, 1),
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
    assert_eq!(start_date, start + SignedDuration::from_hours(24));
    assert_eq!(
        end_date_exclusive,
        start + SignedDuration::from_hours(3 * 24)
    );

    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-standup");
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
async fn a_release_after_a_popup_opened_sends_no_move() {
    // `e` opens the editor through `enter_modal`, `m` the Calendar Manager through
    // `reset_modals_to`.
    for (popup_key, popup) in [('e', Mode::Form), ('m', Mode::CalendarManager)] {
        let (mut app, _) = app_with_mock_events().await;
        let event = snapshot_event(&app, "mock-review");
        let geometry = timed_drag_geometry(&event.id);
        let _ = app.handle_pointer_with_hit_test(
            pointer(12, 10, PointerAction::Press, Some(PointerButton::Primary)),
            Some(&geometry),
        );
        let _ = app.handle_pointer_with_hit_test(
            pointer(12, 17, PointerAction::Move, Some(PointerButton::Primary)),
            Some(&geometry),
        );
        assert!(app.drag_session.event_id.is_some());
        let _ = app.handle_key(KeyEvent::new(KeyCode::Char(popup_key), KeyModifiers::NONE));
        assert_eq!(app.mode(), popup);
        // The popup covers the grid, so the release has no calendar target.
        let action = app.handle_pointer_with_hit_test(
            pointer(12, 17, PointerAction::Release, Some(PointerButton::Primary)),
            None,
        );
        assert_eq!(action, None, "{popup_key}");
        assert_eq!(app.drag_session, DragSession::default(), "{popup_key}");
        assert_eq!(app.mode(), popup);
    }
}
