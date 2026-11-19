use super::*;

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
async fn the_wheel_scrolls_the_help_popup_and_stops_at_the_limit() {
    let (mut app, _) = app_with_mock_events().await;
    app.enter_modal(Modal::Help { scroll: 2 });
    app.limit_help_scroll(4);
    let _ = app.handle_pointer(wheel(1));
    assert_eq!(app.help_scroll(), Some(3));
    let _ = app.handle_pointer(wheel(-1));
    assert_eq!(app.help_scroll(), Some(2));
    for _ in 0..10 {
        let _ = app.handle_pointer(wheel(1));
    }
    assert_eq!(app.help_scroll(), Some(4));
}

#[tokio::test]
async fn the_wheel_changes_nothing_in_other_popups() {
    let (mut app, _) = app_with_mock_events().await;
    app.zoom = Zoom::Days(1);
    app.enter_modal(Modal::Help { scroll: 3 });
    app.limit_help_scroll(9);
    app.enter_modal(Modal::DateJump(tuilibr::text_field::TextField::default()));
    let start = app.timeline_start_minute;
    let _ = app.handle_pointer(wheel(1));
    let _ = app.handle_pointer(wheel(-1));
    app.leave_modal();
    assert_eq!(app.help_scroll(), Some(3));
    assert_eq!(app.timeline_start_minute, start);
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
