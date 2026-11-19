//! The row of a text input: a prefix, the visible window of the field, a suffix and the
//! terminal cursor at the cursor of the field.

use super::width::display_width;
use ratatui::{
    Frame,
    layout::{Position, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};
use tuilibr::text_field::TextField;

/// One text input row. The field shows the window that keeps its cursor in view.
pub(in crate::ui) struct InputRow<'a> {
    prefix: Span<'static>,
    field: &'a TextField,
    style: Style,
    suffix: Span<'static>,
}

impl<'a> InputRow<'a> {
    /// Starts a row with the text before the field and the style of the field text.
    pub(in crate::ui) fn new(prefix: Span<'static>, field: &'a TextField, style: Style) -> Self {
        Self {
            prefix,
            field,
            style,
            suffix: Span::raw(""),
        }
    }

    /// Adds a text after the field. A long field pushes it out of the row.
    pub(in crate::ui) fn with_suffix(mut self, suffix: Span<'static>) -> Self {
        self.suffix = suffix;
        self
    }

    /// Gives the columns of the field window in a row of `row_width` columns, so that the
    /// viewport sync and the draw use the same window.
    pub(in crate::ui) fn field_width(&self, row_width: u16) -> usize {
        usize::from(row_width).saturating_sub(display_width(&self.prefix.content))
    }

    /// Builds the row for `row_width` columns and gives the column of the cursor in it.
    pub(in crate::ui) fn line(&self, row_width: u16) -> (Line<'static>, u16) {
        let (window, column) = self.field.visible(self.field_width(row_width));
        let cursor = display_width(&self.prefix.content) + column;
        let line = Line::from(vec![
            self.prefix.clone(),
            Span::styled(window, self.style),
            self.suffix.clone(),
        ]);
        (line, u16::try_from(cursor).unwrap_or(u16::MAX))
    }

    /// Draws the row into the first row of `area` and puts the terminal cursor into the field.
    pub(in crate::ui) fn draw(&self, frame: &mut Frame<'_>, area: Rect, style: Style) {
        let (line, column) = self.line(area.width);
        frame.render_widget(Paragraph::new(line).style(style), area);
        set_cursor(frame, area, column);
    }
}

/// Puts the terminal cursor at `column` of the first row of `area`. The terminal then shows
/// where the next typed character goes.
pub(in crate::ui) fn set_cursor(frame: &mut Frame<'_>, area: Rect, column: u16) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let x = area.x.saturating_add(column.min(area.width - 1));
    frame.set_cursor_position(Position::new(x, area.y));
}
