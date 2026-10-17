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
pub use theme::{Palette, install_palette, palette};

use crate::{
    app::{AgendaAnchor, App, Modal, RecurrenceMutationAction, View},
    layout::{AgendaRows, FrameLayout, TimelineLayout, content_inner},
};
use agenda::draw_agenda;
use calendar_manager::{
    draw_calendar_create_form, draw_calendar_delete_confirm, draw_calendar_edit_form,
    draw_calendar_manager, draw_calendar_manager_details,
};
use chrome::{draw_footer, draw_header, draw_sidebar};
use modals::{
    draw_date_jump, draw_delete, draw_details, draw_discard_confirm, draw_form, draw_help,
    draw_palette, draw_quick_add, draw_recurring_scope, draw_search,
};
use month::draw_month;
use ratatui::{Frame, layout::Rect, style::Style, widgets::Block};
use timeline::draw_timeline_view;

pub fn draw(frame: &mut Frame<'_>, app: &App) {
    frame.render_widget(
        Block::default().style(Style::default().bg(palette().bg)),
        frame.area(),
    );
    let layout = FrameLayout::new(frame.area(), app.sidebar_visible);
    draw_header(frame, app, layout.header);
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
/// This is intentionally the only layout-to-state bridge: it selects which
/// rows are initially visible and clears Agenda focus that would defeat Today,
/// while timeline rectangles remain pure geometry.
pub fn sync_timeline_viewport(app: &mut App, frame_area: Rect) {
    let layout = FrameLayout::new(frame_area, app.sidebar_visible);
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
    let events = app.visible_events();
    let Some(grid_rows) =
        TimelineLayout::new(app, layout.content, &events).map(|timeline| timeline.grid_height)
    else {
        return;
    };
    app.refresh_auto_timeline_viewport(grid_rows);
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
    async fn auto_timeline_viewport_uses_the_rendered_grid_height_and_keeps_manual_scroll() {
        let mut app = august_27_mixed_event_app().await;
        app.view = View::Day;
        sync_timeline_viewport(&mut app, Rect::new(0, 0, 120, 32));
        assert!(
            (7 * 60..=9 * 60).contains(&app.timeline_start_minute),
            "auto start={} should expose the working cluster",
            app.timeline_start_minute
        );

        app.scroll_timeline(6 * 60);
        let manual = app.timeline_start_minute;
        sync_timeline_viewport(&mut app, Rect::new(0, 0, 120, 32));
        assert_eq!(app.timeline_start_minute, manual);
    }
}
