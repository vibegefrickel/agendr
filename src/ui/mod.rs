mod agenda;
mod calendar_manager;
mod chrome;
mod key_hints;
mod modals;
mod month;
#[cfg(test)]
pub(crate) mod test_support;
mod text;
mod theme;
mod timeline;

pub use crate::layout::calendar_hit_geometry;
pub use theme::{Palette, palette};

use crate::{
    app::{AgendaAnchor, App, Modal, RecurrenceMutationAction, View},
    layout::{AgendaRows, FrameLayout, TimelineLayout, content_inner},
};
use agenda::draw_agenda;
use calendar_manager::{
    draw_calendar_create_form, draw_calendar_delete_confirm, draw_calendar_edit_form,
    draw_calendar_manager, draw_calendar_manager_details,
};
use chrome::{draw_footer, draw_sidebar};
use modals::{
    draw_date_jump, draw_delete, draw_details, draw_discard_confirm, draw_form, draw_help,
    draw_palette, draw_quick_add, draw_recurring_scope, draw_search,
};
use month::draw_month;
use ratatui::{Frame, layout::Rect};
use timeline::draw_timeline_view;

pub fn draw(frame: &mut Frame<'_>, app: &App) {
    let layout = FrameLayout::new(frame.area(), app.sidebar_visible);
    if let Some(sidebar) = layout.sidebar {
        draw_sidebar(frame, app, sidebar);
    }
    if app.mode().is_calendar_manager() {
        draw_calendar_manager(frame, app, layout.content);
    } else {
        match app.view {
            View::Day | View::Week => draw_timeline_view(frame, app, layout.content),
            View::Month => draw_month(frame, app, layout.content),
            View::Agenda => draw_agenda(frame, app, layout.content),
        }
    }
    draw_footer(frame, app, layout.footer);
    draw_modal(frame, app, layout.body);
}

/// Draws the top overlay from the state that it owns. A tall overlay stays inside `body`.
fn draw_modal(frame: &mut Frame<'_>, app: &App, body: Rect) {
    let Some(modal) = app.modal() else {
        return;
    };
    match modal {
        Modal::Calendars | Modal::CalendarManager => {}
        Modal::CalendarManagerDetails => draw_calendar_manager_details(frame, app, body),
        Modal::CalendarCreate(form) => draw_calendar_create_form(frame, app, form, body),
        Modal::CalendarEdit(form) => draw_calendar_edit_form(frame, app, form, body),
        Modal::CalendarDeleteConfirm(confirmation) => {
            draw_calendar_delete_confirm(frame, app, confirmation, body);
        }
        Modal::QuickAdd(input) => draw_quick_add(frame, app, input, body),
        Modal::Details { scroll } => draw_details(frame, app, *scroll, body),
        Modal::Search(search) => draw_search(frame, app, search, body),
        Modal::Palette(palette) => draw_palette(frame, app, palette, body),
        Modal::DateJump(input) => draw_date_jump(frame, input, body),
        Modal::Form(form) => draw_form(frame, app, form, body),
        Modal::DiscardConfirm => draw_discard_confirm(frame, body),
        Modal::Delete(flow) => draw_delete(frame, app, flow, body),
        Modal::RecurringScope(pending) => draw_recurring_scope(
            frame,
            if pending.action == RecurrenceMutationAction::Delete {
                "Delete recurring event"
            } else {
                "Edit recurring event"
            },
            body,
        ),
        Modal::Help { scroll } => draw_help(frame, *scroll, body),
    }
}

/// Gives the application the actual viewport height before rendering.
/// This is intentionally the only layout-to-state bridge: it clears Agenda focus that would
/// defeat Today and puts an automatic timeline at the day start, while timeline rectangles
/// remain pure geometry.
pub fn sync_timeline_viewport(app: &mut App, frame_area: Rect) {
    let layout = FrameLayout::new(frame_area, app.sidebar_visible);
    if let Some(limit) = modals::details_scroll_limit(app, frame_area, layout.body) {
        app.limit_details_scroll(limit);
    }
    if app.view == View::Agenda && app.agenda_anchor == AgendaAnchor::Today {
        let height = content_inner(layout.content).height;
        let events = app.visible_events();
        let selected_row = AgendaRows::new(app, &events).first_row_of(app.selected_event);
        app.reanchor_agenda_selection(selected_row, height);
        return;
    }
    if !matches!(app.view, View::Day | View::Week) || app.mode().is_calendar_manager() {
        return;
    }
    app.refresh_auto_timeline_viewport();
    // The layout moves the start up when midnight leaves spare rows. The state follows the
    // view, so that the next scroll moves the view at once.
    let effective_start = {
        let events = app.visible_events();
        TimelineLayout::new(app, layout.content, &events)
            .map(|timeline| timeline.viewport.start_minute)
    };
    if let Some(start_minute) = effective_start {
        app.timeline_start_minute = start_minute;
    }
}

#[cfg(test)]
mod tests {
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
}
