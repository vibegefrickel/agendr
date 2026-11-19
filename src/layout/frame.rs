//! The split of the screen into the body, the status bar and the omnibox.

use ratatui::{
    layout::{Constraint, Layout, Rect},
    widgets::{Block, Padding},
};

/// The minimum rows of the body.
const MIN_BODY_ROWS: u16 = 6;
/// The rows of the status bar.
const BAR_ROWS: u16 = 1;
/// The rows of the omnibox. agendr has no multi-line draft, so the omnibox keeps one row.
const OMNIBOX_ROWS: u16 = 1;

/// The screen regions that the drawing, the hit testing and the viewport sync share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FrameLayout {
    /// The rows above the status bar. The active view, the Calendar Manager and the popups stay
    /// in it. They start at the top of the screen.
    pub(crate) body: Rect,
    /// The status bar, under the body.
    pub(crate) bar: Rect,
    /// The omnibox, the last row: a question, a typed line or the status text.
    pub(crate) omnibox: Rect,
}

impl FrameLayout {
    /// Splits the screen once, so that every consumer of a frame gets the same rectangles.
    pub(crate) fn new(area: Rect) -> Self {
        let [body, bar, omnibox] = Layout::vertical([
            Constraint::Min(MIN_BODY_ROWS),
            Constraint::Length(BAR_ROWS),
            Constraint::Length(OMNIBOX_ROWS),
        ])
        .areas(area);
        Self { body, bar, omnibox }
    }
}

/// Gives the inner area of a view block, so that the geometry matches `ui::text::content_block`.
pub(crate) fn content_inner(area: Rect) -> Rect {
    Block::new().padding(Padding::horizontal(1)).inner(area)
}

/// Splits the inner area of a view block into the title row and the grid below it, as the Year
/// and the Years level show them.
pub(super) fn title_and_grid(area: Rect) -> (Rect, Rect) {
    let inner = content_inner(area);
    let title = Rect::new(inner.x, inner.y, inner.width, 1);
    let grid = Rect::new(
        inner.x,
        inner.y.saturating_add(1),
        inner.width,
        inner.height.saturating_sub(1),
    );
    (title, grid)
}

/// Gives the start of block `index` of `count` blocks of `size` in `length`. The gaps between
/// the blocks and to the two edges are equal, apart from a rounding of one.
pub(super) fn spread(start: u16, length: u16, count: u16, size: u16, index: u16) -> u16 {
    let free = u32::from(length.saturating_sub(count * size));
    let offset = free * u32::from(index + 1) / u32::from(count + 1);
    start + u16::try_from(offset).unwrap_or(0) + index * size
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_body_takes_every_row_above_the_bar_and_the_omnibox() {
        let layout = FrameLayout::new(Rect::new(0, 0, 120, 40));
        assert_eq!(layout.body, Rect::new(0, 0, 120, 38));
        assert_eq!(layout.bar, Rect::new(0, 38, 120, 1));
        assert_eq!(layout.omnibox, Rect::new(0, 39, 120, 1));
    }

    #[test]
    fn a_low_screen_keeps_the_minimum_body_above_the_two_rows() {
        let layout = FrameLayout::new(Rect::new(0, 0, 80, 8));
        assert_eq!(layout.body, Rect::new(0, 0, 80, 6));
        assert_eq!(layout.bar, Rect::new(0, 6, 80, 1));
        assert_eq!(layout.omnibox, Rect::new(0, 7, 80, 1));
    }

    #[test]
    fn the_content_inner_area_drops_only_the_horizontal_padding() {
        assert_eq!(
            content_inner(Rect::new(0, 0, 120, 38)),
            Rect::new(1, 0, 118, 38)
        );
        assert_eq!(content_inner(Rect::new(0, 0, 3, 1)), Rect::new(1, 0, 1, 1));
    }
}
