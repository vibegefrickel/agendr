use super::events::{box_inner, run_label};
use super::*;
use crate::layout::{timeline_runs, timeline_segments};
use crate::ui::calendar_colors::calendar_color_of;
use crate::ui::text::fit_label_lines;
use crate::ui::theme::accent_style;
use crate::{
    app::{ClockZone, Zoom},
    backend::CalendarBackend,
    config::Config,
    hit_test::{CalendarHitGeometry, CalendarHitTarget},
    layout::item_for_day_in,
    model::{AuthorizationStatus, Snapshot},
    ui::{
        calendar_hit_geometry, draw,
        test_support::{august_27_mixed_event_app, dense_day_app, fixture_local_utc, rendered},
    },
};
use chrono::{Duration, NaiveDate, Utc};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend, style::Color};

mod august_27;
mod boxes;
mod details;
mod drag;
mod fortnight;
mod grid;
mod labels;
mod today;

/// Reads the symbols of the first row of `rect` from the buffer.
fn row_text(buffer: &ratatui::buffer::Buffer, rect: Rect) -> String {
    (rect.x..rect.right())
        .map(|x| buffer[(x, rect.y)].symbol())
        .collect()
}

/// Starts a drag on `event_id` and moves it to `target`, as a pointer drag does.
fn drag_to(app: &mut App, event_id: &str, target: CalendarHitTarget) {
    assert!(app.start_drag_session(
        event_id.into(),
        CalendarHitTarget::ExistingEvent {
            event_id: event_id.into(),
        },
    ));
    assert!(app.update_drag_preview(target));
}
