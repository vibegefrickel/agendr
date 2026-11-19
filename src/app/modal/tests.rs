use super::*;
use crate::app::{
    Zoom,
    palette::PaletteCommand,
    test_support::{app_with_mock_events, key},
    timeline::TimelineViewportOwner,
};
use crate::{config::Config, model::Snapshot};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[tokio::test]
async fn modal_stack_returns_palette_after_cancelling_date_jump() {
    let (mut app, _) = app_with_mock_events().await;

    app.handle_key(key(':'));
    assert_eq!(app.mode(), Mode::Palette);
    assert_eq!(app.modal_stack.len(), 1);
    app.execute_palette(PaletteCommand::GoToDate);
    assert_eq!(app.mode(), Mode::DateJump);
    assert_eq!(app.modal_stack.len(), 2);

    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Palette);
    assert_eq!(app.modal_stack.len(), 1);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Normal);
    assert!(app.modal_stack.is_empty());
}

#[tokio::test]
async fn details_actions_return_to_details_without_losing_context() {
    let (mut app, _) = app_with_mock_events().await;
    app.selected_event = 1;
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Details);
    app.scroll_modal(|_| 4);
    let selected_id = app.selected_event_ref().unwrap().id.clone();

    app.handle_key(key('e'));
    assert_eq!(app.mode(), Mode::Form);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Details);
    assert_eq!(app.detail_scroll(), Some(4));
    assert_eq!(app.selected_event_ref().unwrap().id, selected_id);

    app.handle_key(key('d'));
    assert_eq!(app.mode(), Mode::Delete);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Details);
    assert_eq!(app.selected_event_ref().unwrap().id, selected_id);
}

#[tokio::test]
async fn recurring_scope_and_dirty_discard_confirm_restore_their_callers() {
    let (mut app, _) = app_with_mock_events().await;
    app.selected_event = 0;
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app.handle_key(key('e'));
    assert_eq!(app.mode(), Mode::RecurringEditScope);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Details);

    app.leave_modal();
    app.selected_event = 1;
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app.handle_key(key('e'));
    app.handle_key(key('x'));
    assert!(app.event_form().unwrap().dirty);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::DiscardConfirm);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Form);
    assert!(app.event_form().is_some());
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::DiscardConfirm);
    app.handle_key(key('n'));
    assert_eq!(app.mode(), Mode::Details);
    assert!(app.event_form().is_none());
}

#[tokio::test]
async fn details_anchor_survives_row_changes_and_close_restores_the_occurrence() {
    let (mut app, _) = app_with_mock_events().await;
    let original_id = app.selected_event_ref().unwrap().id.clone();
    app.zoom = Zoom::Days(1);
    app.timeline_start_minute = 11 * 60;
    app.timeline_viewport_owner = TimelineViewportOwner::Manual;
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Details);

    // A refresh can reorder the rows while the Details are open. The action still finds the
    // anchored occurrence.
    app.selected_event = 1;
    assert_eq!(app.details_event_ref().unwrap().id, original_id);
    app.handle_key(key('e'));
    assert_eq!(
        app.recurring_mutation()
            .map(|pending| pending.event_id.as_str()),
        Some(original_id.as_str())
    );
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Details);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(app.selected_event_ref().unwrap().id, original_id);
    assert_eq!(app.timeline_start_minute, 11 * 60);
    assert_eq!(app.timeline_viewport_owner, TimelineViewportOwner::Manual);
}

#[tokio::test]
async fn duplicate_cancel_returns_to_details_with_the_original_occurrence() {
    let (mut app, _) = app_with_mock_events().await;
    app.selected_event = app
        .visible_events()
        .iter()
        .position(|event| !event.has_recurrence)
        .unwrap();
    let original_id = app.selected_event_ref().unwrap().id.clone();
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app.handle_key(KeyEvent::new(KeyCode::Char('D'), KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Form);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Details);
    assert_eq!(app.details_event_ref().unwrap().id, original_id);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.selected_event_ref().unwrap().id, original_id);
}

#[tokio::test]
async fn the_date_jump_types_into_its_own_buffer_and_not_into_the_palette() {
    let (mut app, _) = app_with_mock_events().await;
    app.handle_key(key(':'));
    for character in "date".chars() {
        app.handle_key(key(character));
    }
    app.execute_palette(PaletteCommand::GoToDate);
    for character in "2026".chars() {
        app.handle_key(key(character));
    }
    assert_eq!(app.input_line(), Some("2026"));

    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Palette);
    assert_eq!(app.query_list().unwrap().query.text(), "");
}

#[tokio::test]
async fn a_confirmed_save_closes_the_editor_below_the_discard_question() {
    let (mut app, _) = app_with_mock_events().await;
    app.handle_key(key('n'));
    app.handle_key(key('x'));
    let save = app
        .handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
        .unwrap();
    let session = crate::app::test_support::dispatch_session(&mut app, save);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::DiscardConfirm);

    app.apply_update(crate::app::WorkerUpdate::MutationSucceeded {
        session,
        effect: crate::app::MutationEffect::Created {
            event_id: "created".into(),
            interval: (chrono::Utc::now(), chrono::Utc::now()),
        },
    });
    assert_eq!(app.mode(), Mode::Normal);
    assert!(app.event_form().is_none());
}

#[tokio::test]
async fn the_details_scroll_stops_at_the_limit_of_the_renderer() {
    let (mut app, _) = app_with_mock_events().await;
    app.selected_event = 1;
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Details);
    app.limit_details_scroll(3);

    for _ in 0..40 {
        app.handle_key(key('j'));
    }
    assert_eq!(app.detail_scroll(), Some(3));
    app.handle_key(key('k'));
    assert_eq!(app.detail_scroll(), Some(2));

    // A smaller limit, for example after a resize, pulls the offset back at once.
    app.limit_details_scroll(1);
    assert_eq!(app.detail_scroll(), Some(1));
}

#[tokio::test]
async fn the_form_accessors_skip_the_other_overlays() {
    let (mut app, _) = app_with_mock_events().await;
    app.enter_modal(Modal::Help { scroll: 0 });
    assert!(app.event_form().is_none());
    assert!(app.event_form_mut().is_none());
}

#[test]
fn a_replace_on_an_empty_stack_opens_the_overlay() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.replace_modal(Modal::Help { scroll: 0 });
    assert_eq!(app.mode(), Mode::Help);
    assert_eq!(app.modal_stack.len(), 1);
}

#[tokio::test]
async fn closing_the_details_of_a_removed_event_clears_the_selection() {
    let (mut app, _) = app_with_mock_events().await;
    let id = app.selected_event_ref().unwrap().id.clone();
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Details);
    app.snapshot.events.retain(|event| event.id != id);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(app.selected_event, usize::MAX);
    assert!(app.interaction_context.is_none());
}
