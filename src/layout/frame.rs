//! The split of the screen into the header, the content, the sidebar and the footer.

use ratatui::{
    layout::{Constraint, Layout, Rect},
    widgets::{Block, Padding},
};

/// The rows of the header bar.
const HEADER_ROWS: u16 = 3;
/// The minimum rows of the content area.
const MIN_CONTENT_ROWS: u16 = 6;
/// The rows of the footer bar.
const FOOTER_ROWS: u16 = 2;
/// The columns of the calendar sidebar.
const SIDEBAR_COLUMNS: u16 = 28;
/// The minimum columns of the view next to the sidebar.
const MIN_VIEW_COLUMNS: u16 = 24;
/// The content width below which the sidebar stays hidden.
const SIDEBAR_MIN_CONTENT_COLUMNS: u16 = 64;

/// The screen regions that the drawing, the hit testing and the viewport sync share.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct FrameLayout {
    /// The header bar.
    pub(crate) header: Rect,
    /// The rows between the header and the footer, where the popups stay.
    pub(crate) body: Rect,
    /// The area of the active view, right of the sidebar when the sidebar shows.
    pub(crate) content: Rect,
    /// The calendar sidebar, if it is visible and the terminal is wide enough.
    pub(crate) sidebar: Option<Rect>,
    /// The footer bar.
    pub(crate) footer: Rect,
}

impl FrameLayout {
    /// Splits the screen once, so that every consumer of a frame gets the same rectangles.
    pub(crate) fn new(area: Rect, sidebar_visible: bool) -> Self {
        let rows = Layout::vertical([
            Constraint::Length(HEADER_ROWS),
            Constraint::Min(MIN_CONTENT_ROWS),
            Constraint::Length(FOOTER_ROWS),
        ])
        .split(area);
        let (sidebar, content) = if sidebar_visible && rows[1].width >= SIDEBAR_MIN_CONTENT_COLUMNS
        {
            let panes = Layout::horizontal([
                Constraint::Length(SIDEBAR_COLUMNS),
                Constraint::Min(MIN_VIEW_COLUMNS),
            ])
            .split(rows[1]);
            (Some(panes[0]), panes[1])
        } else {
            (None, rows[1])
        };
        Self {
            header: rows[0],
            body: rows[1],
            content,
            sidebar,
            footer: rows[2],
        }
    }
}

/// Gives the inner area of a view block, so that the geometry matches `ui::text::content_block`.
pub(crate) fn content_inner(area: Rect) -> Rect {
    Block::bordered()
        .padding(Padding::horizontal(1))
        .inner(area)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sidebar_needs_a_wide_content_row() {
        let wide = FrameLayout::new(Rect::new(0, 0, 120, 40), true);
        assert_eq!(wide.header, Rect::new(0, 0, 120, 3));
        assert_eq!(wide.body, Rect::new(0, 3, 120, 35));
        assert_eq!(wide.sidebar, Some(Rect::new(0, 3, 28, 35)));
        assert_eq!(wide.content, Rect::new(28, 3, 92, 35));
        assert_eq!(wide.footer, Rect::new(0, 38, 120, 2));

        let narrow = FrameLayout::new(Rect::new(0, 0, 63, 24), true);
        assert_eq!(narrow.sidebar, None);
        assert_eq!(narrow.content, Rect::new(0, 3, 63, 19));

        let hidden = FrameLayout::new(Rect::new(0, 0, 120, 40), false);
        assert_eq!(hidden.sidebar, None);
        assert_eq!(hidden.content, Rect::new(0, 3, 120, 35));
    }

    #[test]
    fn the_content_inner_area_drops_the_border_and_the_padding() {
        assert_eq!(
            content_inner(Rect::new(0, 3, 120, 35)),
            Rect::new(2, 4, 116, 33)
        );
        assert_eq!(content_inner(Rect::new(0, 0, 3, 1)), Rect::new(2, 1, 0, 0));
    }
}
