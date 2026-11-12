//! The split of the screen into the content, the sidebar and the footer.

use ratatui::{
    layout::{Constraint, Layout, Rect},
    widgets::{Block, Padding},
};

/// The minimum rows of the content area.
const MIN_CONTENT_ROWS: u16 = 6;
/// The rows of the footer bar: the status line and the message line under it.
const FOOTER_ROWS: u16 = 2;
/// The columns of the calendar sidebar.
const SIDEBAR_COLUMNS: u16 = 28;
/// The minimum columns of the view next to the sidebar.
const MIN_VIEW_COLUMNS: u16 = 24;
/// If the content is narrower than this, the sidebar stays hidden.
const SIDEBAR_MIN_CONTENT_COLUMNS: u16 = 64;

/// The screen regions that the drawing, the hit testing and the viewport sync share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FrameLayout {
    /// The rows above the footer, where the popups stay. They start at the top of the screen.
    pub(crate) body: Rect,
    /// The area of the active view. If the sidebar shows, the area starts right of it.
    pub(crate) content: Rect,
    /// The calendar sidebar. If the sidebar is hidden or the terminal is too narrow, this is
    /// `None`.
    pub(crate) sidebar: Option<Rect>,
    /// The footer bar.
    pub(crate) footer: Rect,
}

impl FrameLayout {
    /// Splits the screen once, so that every consumer of a frame gets the same rectangles.
    pub(crate) fn new(area: Rect, sidebar_visible: bool) -> Self {
        let rows = Layout::vertical([
            Constraint::Min(MIN_CONTENT_ROWS),
            Constraint::Length(FOOTER_ROWS),
        ])
        .split(area);
        let (sidebar, content) = if sidebar_visible && rows[0].width >= SIDEBAR_MIN_CONTENT_COLUMNS
        {
            let panes = Layout::horizontal([
                Constraint::Length(SIDEBAR_COLUMNS),
                Constraint::Min(MIN_VIEW_COLUMNS),
            ])
            .split(rows[0]);
            (Some(panes[0]), panes[1])
        } else {
            (None, rows[0])
        };
        Self {
            body: rows[0],
            content,
            sidebar,
            footer: rows[1],
        }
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
    fn the_sidebar_needs_a_wide_content_row() {
        let wide = FrameLayout::new(Rect::new(0, 0, 120, 40), true);
        assert_eq!(wide.body, Rect::new(0, 0, 120, 38));
        assert_eq!(wide.sidebar, Some(Rect::new(0, 0, 28, 38)));
        assert_eq!(wide.content, Rect::new(28, 0, 92, 38));
        assert_eq!(wide.footer, Rect::new(0, 38, 120, 2));

        let narrow = FrameLayout::new(Rect::new(0, 0, 63, 24), true);
        assert_eq!(narrow.sidebar, None);
        assert_eq!(narrow.content, Rect::new(0, 0, 63, 22));

        let hidden = FrameLayout::new(Rect::new(0, 0, 120, 40), false);
        assert_eq!(hidden.sidebar, None);
        assert_eq!(hidden.content, Rect::new(0, 0, 120, 38));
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
