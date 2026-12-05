use super::*;
use crate::ui::test_support::press_on_event;
use jiff::civil::date;

#[tokio::test]
async fn e_and_enter_dispatch_the_same_event_action() {
    let (mut keyboard, _) = app_with_mock_events().await;
    keyboard.selected_event = 0;
    keyboard.handle_key(key('e'));
    assert_eq!(keyboard.mode(), Mode::RecurringEditScope);

    let (mut enter, _) = app_with_mock_events().await;
    enter.selected_event = 0;
    enter.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(enter.mode(), Mode::RecurringEditScope);

    assert_eq!(keyboard.recurring_mutation(), enter.recurring_mutation());
}

#[tokio::test]
async fn x_and_the_delete_command_dispatch_the_same_delete_workflow() {
    // A single event takes each source to the delete confirmation, not to the scope question.
    let (mut keyboard, _) = app_with_mock_events().await;
    keyboard.selected_event = 1;
    let event_id = keyboard.selected_event_ref().unwrap().id.clone();
    keyboard.handle_key(key('x'));

    let (mut command, _) = app_with_mock_events().await;
    command.selected_event = 1;
    assert!(run_command_line(&mut command, "delete").is_none());

    for app in [&keyboard, &command] {
        assert_eq!(app.mode(), Mode::Delete);
        let flow = app.delete_flow().unwrap();
        assert_eq!(flow.event_id, event_id);
        assert_eq!(flow.span(), EventSpan::ThisEvent);
        assert_eq!(flow.recurrence_scope, None);
    }
}

#[tokio::test]
async fn delete_bang_deletes_a_single_event_without_the_question() {
    let (mut app, _) = app_with_mock_events().await;
    app.selected_event = 1;
    let event_id = app.selected_event_ref().unwrap().id.clone();
    let Some(EventMutation::Delete {
        event_id: deleted,
        span,
        recurrence_scope,
    }) = event_mutation(run_command_line(&mut app, "delete!"))
    else {
        panic!(":delete! must delete at once");
    };
    assert_eq!(deleted, event_id);
    assert_eq!(span, EventSpan::ThisEvent);
    assert_eq!(recurrence_scope, None);
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn delete_bang_on_a_recurring_event_asks_only_for_the_scope() {
    let (mut app, _) = app_with_mock_events().await;
    app.selected_event = 0;
    assert!(run_command_line(&mut app, "delete!").is_none());
    assert_eq!(app.mode(), Mode::RecurringDeleteScope);
    let Some(EventMutation::Delete {
        span,
        recurrence_scope,
        ..
    }) = event_mutation(app.handle_key(key('1')))
    else {
        panic!("the scope answer of :delete! must delete without the delete question");
    };
    assert_eq!(span, EventSpan::ThisEvent);
    assert_eq!(recurrence_scope, Some(RecurrenceMutationScope::ThisEvent));
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn the_delete_command_without_a_selection_names_the_missing_event() {
    let (mut app, _) = app_with_mock_events().await;
    app.clear_event_selection();
    assert!(run_command_line(&mut app, "delete").is_none());
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(status_text(&app), Some("Select an event first"));
}

#[tokio::test]
async fn action_dispatcher_rejects_a_stale_event_identity() {
    let (mut app, _) = app_with_mock_events().await;
    app.execute_action(UserAction::DeleteEvent {
        id: "removed-event".into(),
        ask: true,
    });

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
    assert!(press_on_event(&mut app, &event.id));
    assert!(!app.update_drag_preview(CalendarHitTarget::TimedSlot {
        date: app.active_date,
        minute: 15 * 60,
    }));
    assert_eq!(status_text(&app), Some("This calendar is read-only"));
}

#[tokio::test]
async fn event_actions_report_when_no_event_is_selected() {
    let mut app = app_on_fixed_day().await;
    app.clear_event_selection();

    for character in ['e', 'x', 'D'] {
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
async fn goto_date_action_updates_state_and_shows_notice() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key(':'));
    let target = date(2026, 10, 10);
    let command = app.execute_action(UserAction::GoToDate(target));

    assert!(matches!(
        command,
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, target);
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(status_text(&app), Some("Loading October 2026…"));
}
