use super::*;
use crate::app::Modal;
use crate::ui::{
    draw,
    test_support::{dense_day_app, rendered},
};
use ratatui::{Terminal, backend::TestBackend};

async fn app_with_many_calendars() -> App {
    let mut app = dense_day_app(1, false).await;
    let template = app.snapshot.calendars[0].clone();
    app.snapshot.calendars = (0..30)
        .map(|index| {
            let mut calendar = template.clone();
            calendar.id = format!("many-{index}");
            calendar.title = format!("Zone {index:02}");
            calendar
        })
        .collect();
    app.selected_calendar = 29;
    app
}

#[tokio::test]
async fn the_sidebar_keeps_the_selected_calendar_visible() {
    let mut app = app_with_many_calendars().await;
    app.sidebar_visible = true;
    app.enter_modal(Modal::Calendars);
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    assert!(contents.contains("Zone 29"), "{contents}");
}

#[tokio::test]
async fn the_sidebar_scroll_counts_rows_when_the_titles_are_long() {
    let mut app = app_with_many_calendars().await;
    for calendar in &mut app.snapshot.calendars {
        calendar.title = format!("A very long calendar title {}", calendar.title);
    }
    app.sidebar_visible = true;
    app.enter_modal(Modal::Calendars);
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    assert!(contents.contains("▶ ●"), "{contents}");
}

#[tokio::test]
async fn the_calendar_manager_keeps_the_selected_calendar_visible() {
    let mut app = app_with_many_calendars().await;
    app.enter_modal(Modal::CalendarManager);
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    // The details pane also names the calendar. The marker is only in the list.
    assert!(contents.contains("▶ ●"), "{contents}");
}
