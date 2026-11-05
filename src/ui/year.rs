//! The Year level. Phase 2 draws the twelve small months.

use super::text::{content_block, draw_empty};
use crate::app::App;
use ratatui::{Frame, layout::Rect};

/// Draws the year of the active date as a placeholder.
pub(super) fn draw_year(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let block = content_block();
    let inner = block.inner(area);
    frame.render_widget(block, area);
    draw_empty(
        frame,
        inner,
        &app.active_date.format("%Y").to_string(),
        "The Year level comes in phase 2",
    );
}
