//! The geometry of the `tuilibr::frame::dialog_box`, for the code that needs the inner rect
//! without a draw: the scroll limits and the input widths of the viewport sync.

use ratatui::{
    layout::{Constraint, Rect},
    widgets::{Block, Padding},
};

/// The columns of the two borders and the two padding cells of a dialog box.
pub(in crate::ui) const DIALOG_FRAME: u16 = 4;

/// Gives the inner rect that `dialog_box` returns for `size` in `area`, so that the viewport sync
/// and the draw agree.
pub(in crate::ui) fn dialog_inner(area: Rect, (width, height): (u16, u16)) -> Rect {
    let rect = area.centered(
        Constraint::Length(width.min(area.width.saturating_sub(4))),
        Constraint::Length(height.min(area.height.saturating_sub(2))),
    );
    Block::bordered().padding(Padding::uniform(1)).inner(rect)
}

/// Gives a dialog size as a share of `area`, with a floor of 20 columns and 6 rows, for a box
/// that grows with the screen.
pub(in crate::ui) fn dialog_share(
    area: Rect,
    width_percent: u16,
    height_percent: u16,
) -> (u16, u16) {
    let share = |cells: u16, percent: u16| cells.saturating_mul(percent).saturating_div(100);
    (
        share(area.width, width_percent).max(20),
        share(area.height, height_percent).max(6),
    )
}
