mod agenda;
mod calendar_colors;
mod calendar_manager;
mod chrome;
mod drag_preview;
mod key_hints;
mod modals;
mod month;
#[cfg(test)]
pub(crate) mod test_support;
mod text;
mod theme;
mod timeline;
mod year;

pub use crate::layout::calendar_hit_geometry;
pub use theme::{Palette, palette};

use crate::{
    app::{AgendaAnchor, App, AppCommand, Modal, RecurrenceMutationAction, Zoom},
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
    draw_insert_line, draw_palette, draw_recurring_scope, draw_search,
};
use month::draw_month;
use ratatui::{Frame, layout::Rect};
use timeline::draw_timeline_view;
use year::draw_year;

/// Draws one frame from the state alone: the sidebar, the view of the zoom level, the footer and
/// the top overlay.
pub fn draw(frame: &mut Frame<'_>, app: &App) {
    let layout = FrameLayout::new(frame.area(), app.sidebar_visible);
    if let Some(sidebar) = layout.sidebar {
        draw_sidebar(frame, app, sidebar);
    }
    if app.mode().is_calendar_manager() {
        draw_calendar_manager(frame, app, layout.content);
    } else {
        match app.zoom {
            Zoom::Agenda => draw_agenda(frame, app, layout.content),
            Zoom::Days(_) | Zoom::Fortnight => draw_timeline_view(frame, app, layout.content),
            Zoom::Month => draw_month(frame, app, layout.content),
            Zoom::Year => draw_year(frame, app, layout.content),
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

/// Gives the application the frame size and the viewport height before a draw. It is the only
/// bridge from the layout to the state. It zooms in when the level no longer fits, and then it
/// gives the request of the new range for the worker. It clears the Agenda focus that blocks
/// Today. It puts an automatic timeline at the day start. The timeline rectangles stay pure
/// geometry.
pub fn sync_timeline_viewport(app: &mut App, frame_area: Rect) -> Option<AppCommand> {
    let range_before = app.view_range();
    app.fit_zoom_to_frame(frame_area.width, frame_area.height);
    // A direct change of the active date, such as a search preview, moves no stored start. The
    // shown days do not change here, only the start of the next step.
    app.follow_fortnight();
    sync_viewport(app, frame_area);
    app.range_request_after_change(range_before)
}

/// Gives the popups their scroll limits and the time grid its start row for this frame.
fn sync_viewport(app: &mut App, frame_area: Rect) {
    let layout = FrameLayout::new(frame_area, app.sidebar_visible);
    if let Some(limit) = modals::details_scroll_limit(app, frame_area, layout.body) {
        app.limit_details_scroll(limit);
    }
    if let Some(limit) = modals::help_scroll_limit(app, frame_area, layout.body) {
        app.limit_help_scroll(limit);
    }
    if app.zoom == Zoom::Agenda && app.agenda_anchor == AgendaAnchor::Today {
        let height = content_inner(layout.content).height;
        let events = app.visible_events();
        let selected_row = AgendaRows::new(app, &events).first_row_of(app.selected_event);
        app.reanchor_agenda_selection(selected_row, height);
        return;
    }
    if !app.zoom.has_time_grid() || app.mode().is_calendar_manager() {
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
mod tests;
