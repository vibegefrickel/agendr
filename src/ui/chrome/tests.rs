use super::*;
use crate::app::{EventForm, Modal, QueryList};
use crate::ui::{
    draw,
    test_support::{dense_day_app, rendered},
};
use chrono::Utc;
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

#[tokio::test]
async fn the_wide_status_line_holds_the_date_title_and_ends_with_the_sync_text() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Days(7);
    let line = footer_line(&app, 160).to_string();
    let calendars = app
        .snapshot
        .calendars
        .iter()
        .filter(|calendar| calendar.enabled)
        .count();
    assert!(
        line.starts_with(&format!(
            "  7-DAY · {} · {calendars} calendars · ",
            date_title(&app)
        )),
        "{line:?}"
    );
    assert!(line.ends_with(&format!("{} ", sync_text(&app))), "{line:?}");
    assert_eq!(display_width(&line), 160);
}

#[tokio::test]
async fn the_agenda_status_line_names_the_view_only_in_the_date_title() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Agenda;
    let line = footer_line(&app, 120).to_string();
    assert!(
        line.starts_with(&format!("  {} · ", date_title(&app))),
        "{line:?}"
    );
    assert!(!line.contains("AGENDA"), "{line:?}");
}

#[tokio::test]
async fn a_visible_status_replaces_the_hint_and_the_sync_text() {
    let mut app = dense_day_app(1, false).await;
    app.set_notice("Saved successfully");
    let line = footer_line(&app, 160).to_string();
    assert_eq!(line, " Saved successfully");
    assert!(!line.contains(sync_text(&app)));
}

#[tokio::test]
async fn a_narrow_status_line_truncates_the_hint_before_the_sync_text() {
    let app = dense_day_app(1, false).await;
    let sync = sync_text(&app);
    let line = footer_line(&app, 60).to_string();
    assert!(line.ends_with(&format!(" {sync} ")), "{line:?}");
    assert!(line.contains('…'), "{line:?}");
    assert_eq!(display_width(&line), 60);

    let tiny = footer_line(&app, 10).to_string();
    assert!(!tiny.contains(sync), "{tiny:?}");
    assert!(display_width(&tiny) <= 8, "{tiny:?}");
}

#[tokio::test]
async fn footer_hints_are_contextual_and_fit_narrow_terminals() {
    let mut app = dense_day_app(1, false).await;
    assert!(footer_hint(&app).contains("j/k select · h/l day · +/- zoom"));
    app.zoom = Zoom::Month;
    assert!(footer_hint(&app).contains("j/k week · Tab event · +/- zoom"));
    app.zoom = Zoom::Year;
    assert!(footer_hint(&app).contains("Enter 7 days"));
    app.zoom = Zoom::Agenda;
    assert!(footer_hint(&app).contains("j/k select"));
    app.enter_modal(Modal::Calendars);
    assert!(footer_hint(&app).contains("Space visibility"));
    app.enter_modal(Modal::Details { scroll: 0 });
    assert!(footer_hint(&app).contains("D duplicate"));
    let form = EventForm::new(
        0,
        &app.snapshot.calendars,
        app.active_date,
        9 * 60,
        60,
        app.clock,
    );
    app.enter_modal(Modal::Form(Box::new(form)));
    assert!(footer_hint(&app).contains("Ctrl-S save"));
    app.enter_modal(Modal::Search(QueryList::default()));
    assert!(footer_hint(&app).contains("type query"));

    for width in [200, 160, 120, 100, 80] {
        let text = footer_line(&app, width).to_string();
        assert!(display_width(&text) <= usize::from(width));
        let mut terminal = Terminal::new(TestBackend::new(width, 16)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert_eq!(terminal.backend().buffer().area.width, width);
    }

    let mut terminal = Terminal::new(TestBackend::new(120, 16)).unwrap();
    app.set_error("A deliberately long transient footer message");
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(rendered(&terminal).contains("deliberately long"));
    app.clear_status();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(!rendered(&terminal).contains("deliberately long"));
}

#[tokio::test]
async fn footer_prioritizes_errors_then_backend_failures_then_context_hints() {
    let mut app = dense_day_app(1, false).await;
    app.set_notice("Saved successfully");
    app.visible_range_state =
        crate::app::VisibleRangeState::Failed(crate::app::VisibleRangeError {
            request_id: 1,
            range: app.visible_range_request(),
            error: "offline".into(),
            timestamp: Utc::now(),
        });
    let failed = footer_line(&app, 120).to_string();
    assert!(failed.contains("RANGE FAILED"));
    app.set_error("Permission denied");
    let error = footer_line(&app, 120).to_string();
    assert!(error.contains("Permission denied"));
    app.clear_status();
    app.visible_range_state = crate::app::VisibleRangeState::Ready;
    let normal = footer_line(&app, 120).to_string();
    assert!(normal.contains("+/- zoom · n new · i insert"), "{normal:?}");
    // At 120 columns, the date title of the 7-day level leaves no room for the last keys.
    let wide = footer_line(&app, 160).to_string();
    assert!(wide.contains(": commands · ? help"), "{wide:?}");
}
