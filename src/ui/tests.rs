use super::*;
use crate::{
    hit_test::CalendarHitGeometry,
    ui::test_support::{august_27_mixed_event_app, dense_day_app, rendered},
};
use ratatui::{Terminal, backend::TestBackend};

#[tokio::test]
async fn dense_snapshot_reaches_day_geometry_and_agenda_without_a_limit() {
    let mut app = dense_day_app(10, false).await;
    app.view = View::Day;
    test_support::pin_half_hour_rows(&mut app);
    assert_eq!(app.snapshot.events.len(), 10);
    assert_eq!(app.visible_events().len(), 10);

    let Some(CalendarHitGeometry::Day(geometry)) =
        calendar_hit_geometry(&app, Rect::new(0, 0, 160, 60))
    else {
        panic!("day geometry must be available");
    };
    assert_eq!(geometry.event_regions.len(), 10);

    app.view = View::Agenda;
    let mut terminal = Terminal::new(TestBackend::new(120, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    for index in 0..10 {
        assert!(
            contents.contains(&format!("Dense event {index}")),
            "{contents:?}"
        );
    }
}

#[tokio::test]
async fn the_details_scroll_stops_at_the_end_of_the_text() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = dense_day_app(1, false).await;
    app.view = View::Agenda;
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert!(
        app.details_event_ref().is_some(),
        "Enter opens the Details of the event"
    );
    let area = Rect::new(0, 0, 120, 40);
    for _ in 0..40 {
        sync_timeline_viewport(&mut app, area);
        app.handle_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
    }
    sync_timeline_viewport(&mut app, area);
    let Some(Modal::Details { scroll }) = app.modal() else {
        panic!("Details stays open");
    };
    // A short event fits into the popup, so no press can scroll it.
    assert_eq!(*scroll, 0);
}

#[tokio::test]
async fn the_help_scroll_stops_at_the_end_of_the_text() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = dense_day_app(1, false).await;
    app.handle_key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE));
    let area = Rect::new(0, 0, 80, 24);
    for _ in 0..200 {
        sync_timeline_viewport(&mut app, area);
        app.handle_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
    }
    sync_timeline_viewport(&mut app, area);
    let Some(Modal::Help { scroll }) = app.modal() else {
        panic!("Help stays open");
    };
    let end = *scroll;
    let body = FrameLayout::new(area, app.sidebar_visible).body;
    assert_eq!(end, modals::help_scroll_limit(&app, area, body).unwrap());
    assert!(end > 0, "the help text does not fit into 80x24");
    // One `k` moves the text at once, because the offset stops at the last line.
    app.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE));
    let Some(Modal::Help { scroll }) = app.modal() else {
        panic!("Help stays open");
    };
    assert_eq!(*scroll, end - 1);
}

#[tokio::test]
async fn an_untitled_event_shows_a_placeholder_in_every_view() {
    let mut app = dense_day_app(1, false).await;
    app.snapshot.events[0].title = String::new();
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    for view in [View::Day, View::Week, View::Month, View::Agenda] {
        app.view = view;
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        // The narrow month cell cuts the label after the time.
        assert!(contents.contains("(Untit"), "{view:?}: {contents}");
    }
    app.view = View::Agenda;
    app.handle_key(crossterm::event::KeyEvent::new(
        crossterm::event::KeyCode::Enter,
        crossterm::event::KeyModifiers::NONE,
    ));
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(rendered(&terminal).contains("(Untitled)"));
}

#[tokio::test]
async fn auto_timeline_viewport_starts_at_the_day_start_and_keeps_manual_scroll() {
    let mut app = august_27_mixed_event_app().await;
    app.view = View::Day;
    app.timeline_start_minute = 0;
    sync_timeline_viewport(&mut app, Rect::new(0, 0, 120, 32));
    assert_eq!(app.timeline_start_minute, 8 * 60);

    app.scroll_timeline(60);
    let manual = app.timeline_start_minute;
    sync_timeline_viewport(&mut app, Rect::new(0, 0, 120, 32));
    assert_eq!(app.timeline_start_minute, manual);

    // A scroll past the end stops where midnight is the last row, in the state too.
    app.scroll_timeline(13 * 60);
    sync_timeline_viewport(&mut app, Rect::new(0, 0, 120, 32));
    assert!(
        app.timeline_start_minute < 22 * 60,
        "{}",
        app.timeline_start_minute
    );
    let clamped = app.timeline_start_minute;
    sync_timeline_viewport(&mut app, Rect::new(0, 0, 120, 32));
    assert_eq!(app.timeline_start_minute, clamped);
}
