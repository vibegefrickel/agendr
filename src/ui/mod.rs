mod agenda;
mod calendar_colors;
mod calendar_manager;
mod chrome;
mod drag_preview;
mod modals;
mod month;
#[cfg(test)]
pub(crate) mod test_support;
mod text;
mod theme;
mod timeline;
mod year;
mod years;

pub use crate::layout::{calendar_hit_geometry, calendar_hit_geometry_of};
pub use theme::{Palette, palette};

use crate::{
    app::{AgendaAnchor, App, AppCommand, FrameView, Modal, RecurrenceMutationAction, Zoom},
    layout::{AgendaRows, FrameLayout, content_inner},
};
use agenda::draw_agenda;
use calendar_manager::{
    calendar_form_input_width, draw_calendar_create_form, draw_calendar_delete_confirm,
    draw_calendar_edit_form, draw_calendar_manager, draw_calendar_manager_details,
};
use chrome::{draw_footer, draw_sidebar};
use modals::{
    date_jump_input_width, draw_date_jump, draw_delete, draw_details, draw_discard_confirm,
    draw_form, draw_help, draw_insert_line, draw_palette, draw_recurring_scope, draw_search,
    form_input_width, insert_line_input_width, palette_input_width, search_input_width,
};
use month::draw_month;
use ratatui::{Frame, layout::Rect};
use timeline::draw_timeline_view;
use year::draw_year;
use years::draw_years;

/// Draws one frame from the state alone. It computes its own `FrameView`, so the event loop uses
/// `draw_view` with the view of the viewport sync instead.
pub fn draw(frame: &mut Frame<'_>, app: &App) {
    draw_view(frame, app, &FrameView::new(app, frame.area()));
}

/// Draws one frame from the state and the view of the viewport sync: the sidebar, the view of the
/// zoom level, the footer and the top overlay.
pub fn draw_view(frame: &mut Frame<'_>, app: &App, view: &FrameView) {
    // A resize between the sync and the draw changes the frame area. Then the stored layouts do
    // not fit, and the draw computes a view for the new area.
    let resized;
    let view = if view.area() == frame.area() {
        view
    } else {
        resized = FrameView::new(app, frame.area());
        &resized
    };
    let layout = FrameLayout::new(frame.area(), app.sidebar_visible);
    if let Some(sidebar) = layout.sidebar {
        draw_sidebar(frame, app, sidebar);
    }
    if app.in_calendar_manager() {
        draw_calendar_manager(frame, app, layout.content);
    } else {
        match app.zoom {
            Zoom::Agenda => draw_agenda(frame, app, &view.events(app), layout.content),
            Zoom::Days(_) | Zoom::Fortnight => {
                draw_timeline_view(frame, app, view, layout.content);
            }
            Zoom::Month => draw_month(
                frame,
                app,
                &view.events(app),
                view.month(),
                view.drag_preview(),
                layout.content,
            ),
            Zoom::Year => draw_year(frame, app, view.year(), layout.content),
            Zoom::Years => draw_years(frame, app, view.years(), layout.content),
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
        Modal::InsertLine(input) => draw_insert_line(frame, app, input, body),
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

/// Gives the columns of the focused text field of the top overlay. The draw of the overlay
/// shows the same window.
fn text_input_width(app: &App, frame_area: Rect, body: Rect) -> Option<usize> {
    match app.modal()? {
        Modal::InsertLine(input) => Some(insert_line_input_width(input, body)),
        Modal::DateJump(input) => Some(date_jump_input_width(input, frame_area, body)),
        Modal::Search(search) => Some(search_input_width(search, frame_area, body)),
        Modal::Palette(palette) => Some(palette_input_width(palette, frame_area, body)),
        Modal::Form(form) => form_input_width(form, frame_area, body),
        Modal::CalendarCreate(_) | Modal::CalendarEdit(_) => {
            calendar_form_input_width(app, frame_area, body)
        }
        _ => None,
    }
}

/// Gives the application the frame size and the viewport height before a draw. It is the only
/// bridge from the layout to the state. If the level does not fit, it zooms in, and then it
/// gives the request of the new range for the worker. It clears the Agenda focus that blocks
/// Today. It puts an automatic timeline at the day start. The timeline rectangles stay pure
/// geometry. It also gives the `FrameView` that the draw and the hit geometry of this frame use.
pub fn sync_timeline_viewport(app: &mut App, frame_area: Rect) -> (Option<AppCommand>, FrameView) {
    let range_before = app.view_range();
    app.fit_zoom_to_frame(frame_area.width, frame_area.height);
    // A direct change of the active date, such as a search preview, moves no stored start. The
    // shown days do not change here, only the start of the next step.
    app.follow_fortnight();
    let view = sync_viewport(app, frame_area);
    (app.range_request_after_change(range_before), view)
}

/// Gives the popups their scroll limits and the time grid its start row for this frame. The
/// visible events and the layouts of this frame come out in the `FrameView`.
fn sync_viewport(app: &mut App, frame_area: Rect) -> FrameView {
    let layout = FrameLayout::new(frame_area, app.sidebar_visible);
    if let Some(limit) = modals::details_scroll_limit(app, frame_area, layout.body) {
        app.limit_details_scroll(limit);
    }
    if let Some(limit) = modals::help_scroll_limit(app, frame_area, layout.body) {
        app.limit_help_scroll(limit);
    }
    if let Some(width) = text_input_width(app, frame_area, layout.body) {
        app.scroll_text_into_view(width);
    }
    let in_manager = app.in_calendar_manager();
    if app.zoom == Zoom::Agenda && app.agenda_anchor == AgendaAnchor::Today && !in_manager {
        // The re-anchor changes only the selection, never the visible list.
        let visible = app.visible_event_indices();
        let height = content_inner(layout.content).height;
        let events = app.events_at(&visible);
        let selected_row = AgendaRows::new(app, &events).first_row_of(app.selected_event);
        app.reanchor_agenda_selection(selected_row, height);
        return FrameView::with_visible(app, frame_area, Some(visible));
    }
    let syncs_timeline = app.zoom.has_time_grid() && !in_manager;
    if syncs_timeline {
        app.refresh_auto_timeline_viewport();
    }
    let view = FrameView::new(app, frame_area);
    // If midnight leaves spare rows, the layout moves the start up. The state follows the
    // view, so that the next scroll moves the view at once. The layout stays valid, because it
    // gives the same viewport for its own start.
    if let Some(start_minute) = view
        .timeline()
        .and_then(<[_]>::first)
        .map(|timeline| timeline.viewport.start_minute)
    {
        app.timeline_start_minute = start_minute;
    }
    view
}

#[cfg(test)]
mod tests;
