use crate::{
    app::App,
    ui::{
        text::{InputRow, set_cursor},
        theme::{active_style, palette},
    },
};
use ratatui::{Frame, layout::Rect, style::Style, text::Span, widgets::Paragraph};
use tuilibr::frame::{dialog_box, dialog_rect};
use tuilibr::text_field::TextField;

/// The height of the box: 2 borders, 2 padding rows and the input row.
const HEIGHT: u16 = 5;

/// The share of the body width that the box takes.
const WIDTH_PERCENT: u16 = 82;

/// The hint at the bottom of the box.
const HINT: &str = "Enter editor · Ctrl-S save · Esc cancel";

/// Draws the insert line of the active date: the title and the input row.
pub(in crate::ui) fn draw_insert_line(
    frame: &mut Frame<'_>,
    app: &App,
    input: &TextField,
    body: Rect,
) {
    let title = format!("New event on {}", app.active_date.format("%A, %-d %B %Y"));
    let inner = dialog_box(frame, body, &title, box_size(body), Some(HINT));
    let (input_line, cursor) = input_row(input).line(inner.width);
    frame.render_widget(Paragraph::new(vec![input_line]), inner);
    set_cursor(frame, inner, cursor);
}

/// Gives the columns of the typed line, so that the viewport sync scrolls it.
pub(in crate::ui) fn insert_line_input_width(input: &TextField, body: Rect) -> usize {
    input_row(input).field_width(dialog_rect(body, box_size(body)).width)
}

/// Gives the size of the box. Only the body sets it, so that the input keeps its width.
fn box_size(body: Rect) -> (u16, u16) {
    let width = (body.width.saturating_mul(WIDTH_PERCENT) / 100).max(20);
    (width, HEIGHT)
}

/// Builds the input row: the prompt and the typed line.
fn input_row(input: &TextField) -> InputRow<'_> {
    InputRow::new(
        Span::styled("> ", active_style()),
        input,
        Style::default().fg(palette().text),
    )
}

#[cfg(test)]
mod tests;
