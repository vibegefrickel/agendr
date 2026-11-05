//! The frame and the position of a popup.

use super::fit_hint;
use crate::ui::theme::palette;
use ratatui::{
    layout::{Alignment, Rect},
    style::Style,
    text::Line,
    widgets::{Block, Borders, Padding},
};

/// The rows of a popup block around its content: the two borders and the vertical padding.
const POPUP_FRAME_ROWS: u16 = 4;

/// Drops the vertical padding of a popup that is too short for it, so that no content row is lost.
pub(in crate::ui) fn popup_padding(area_height: u16, content_rows: u16) -> Padding {
    if area_height >= content_rows.saturating_add(POPUP_FRAME_ROWS) {
        Padding::uniform(1)
    } else {
        Padding::horizontal(1)
    }
}

/// Gives the frame of a popup in `area`. The bottom hint shortens to the width of the popup.
pub(in crate::ui) fn popup_block(title: &str, bottom: &str, area: Rect) -> Block<'static> {
    let mut block = Block::default()
        .title(title.to_owned())
        .borders(Borders::ALL)
        .border_style(Style::default().fg(palette().accent))
        .style(Style::default().fg(palette().text))
        .padding(Padding::uniform(1));
    // A blank hint draws no title gap in the bottom border.
    if !bottom.trim().is_empty() {
        let hint = fit_hint(bottom, usize::from(area.width.saturating_sub(2)));
        block = block.title_bottom(Line::from(hint).alignment(Alignment::Center));
    }
    block
}

/// Moves a popup that overlaps the edges of the body into `bounds`, and shortens it to fit.
pub(in crate::ui) fn fit_into(popup: Rect, bounds: Rect) -> Rect {
    if popup.y >= bounds.y && popup.bottom() <= bounds.bottom() {
        return popup;
    }
    let height = popup.height.min(bounds.height);
    Rect::new(
        popup.x,
        bounds.y + (bounds.height - height) / 2,
        popup.width,
        height,
    )
}

/// Gives a centered rect as a part of `area`, with a floor of 20 columns and 6 rows.
pub(in crate::ui) fn centered(area: Rect, width_percent: u16, height_percent: u16) -> Rect {
    let width = area
        .width
        .saturating_mul(width_percent)
        .saturating_div(100)
        .max(20);
    let height = area
        .height
        .saturating_mul(height_percent)
        .saturating_div(100)
        .max(6);
    centered_fixed(area, width.min(area.width), height.min(area.height))
}

/// Gives a centered rect of a fixed size, cut to `area`.
pub(in crate::ui) fn centered_fixed(area: Rect, width: u16, height: u16) -> Rect {
    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width.min(area.width),
        height.min(area.height),
    )
}
