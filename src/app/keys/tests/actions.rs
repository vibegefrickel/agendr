use super::*;

#[tokio::test]
async fn keyboard_palette_and_details_dispatch_the_same_event_action() {
    let (mut keyboard, _) = app_with_mock_events().await;
    keyboard.selected_event = 0;
    keyboard.handle_key(key('e'));
    assert_eq!(keyboard.mode(), Mode::RecurringEditScope);

    let (mut palette, _) = app_with_mock_events().await;
    palette.selected_event = 0;
    palette.handle_key(key(':'));
    palette.execute_palette(PaletteCommand::EditEvent);
    assert_eq!(palette.mode(), Mode::RecurringEditScope);

    let (mut details, _) = app_with_mock_events().await;
    details.selected_event = 0;
    details.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    details.handle_key(key('e'));
    assert_eq!(details.mode(), Mode::RecurringEditScope);

    assert_eq!(keyboard.recurring_mutation(), palette.recurring_mutation());
    assert_eq!(keyboard.recurring_mutation(), details.recurring_mutation());
}

#[tokio::test]
async fn keyboard_palette_and_details_dispatch_the_same_delete_workflow() {
    // A single event takes each source to the delete confirmation, not to the scope question.
    let (mut keyboard, _) = app_with_mock_events().await;
    keyboard.selected_event = 1;
    let event_id = keyboard.selected_event_ref().unwrap().id.clone();
    keyboard.handle_key(key('d'));

    let (mut palette, _) = app_with_mock_events().await;
    palette.selected_event = 1;
    palette.handle_key(key(':'));
    palette.execute_palette(PaletteCommand::DeleteEvent);

    let (mut details, _) = app_with_mock_events().await;
    details.selected_event = 1;
    details.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    details.handle_key(key('d'));

    for app in [&keyboard, &palette, &details] {
        assert_eq!(app.mode(), Mode::Delete);
        let flow = app.delete_flow().unwrap();
        assert_eq!(flow.event_id, event_id);
        assert_eq!(flow.span(), EventSpan::ThisEvent);
        assert_eq!(flow.recurrence_scope, None);
    }
}

#[tokio::test]
async fn action_dispatcher_rejects_a_stale_event_identity() {
    let (mut app, _) = app_with_mock_events().await;
    app.execute_action(UserAction::DeleteEvent("removed-event".into()));

    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(status_text(&app), Some("Event no longer exists"));

    let (mut app, _) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    app.snapshot
        .calendars
        .iter_mut()
        .find(|calendar| calendar.id == event.calendar_id)
        .unwrap()
        .is_writable = false;
    assert!(!app.start_drag_session(
        event.id.clone(),
        CalendarHitTarget::ExistingEvent { event_id: event.id },
    ));
    assert_eq!(status_text(&app), Some("This calendar is read-only"));
}

#[tokio::test]
async fn event_actions_report_when_no_event_is_selected() {
    let mut app = app_on_fixed_day().await;
    app.clear_event_selection();

    for character in ['e', 'd', 'D'] {
        app.clear_status();
        assert!(app.handle_key(key(character)).is_none());
        assert_eq!(app.mode(), Mode::Normal);
        assert_eq!(
            status_text(&app),
            Some("Select an event first"),
            "{character}"
        );
    }

    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(app.mode(), Mode::Normal, "Enter needs a selected event");
}

#[tokio::test]
async fn details_event_action_reports_when_event_is_gone() {
    let mut app = details_with_link("", "").await;
    assert_eq!(app.mode(), Mode::Details);

    app.snapshot.events.clear();
    assert!(app.handle_key(key('e')).is_none());
    assert_eq!(app.mode(), Mode::Details);
    assert_eq!(status_text(&app), Some("Event no longer exists"));
}

#[tokio::test]
async fn goto_date_action_updates_state_and_shows_notice() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key(':'));
    let target = NaiveDate::from_ymd_opt(2026, 10, 10).unwrap();
    let command = app.execute_action(UserAction::GoToDate(target));

    assert!(matches!(
        command,
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, target);
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(status_text(&app), Some("Loading October 2026…"));
}
