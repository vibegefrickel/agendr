use crate::{
    app::App,
    text_field::TextField,
    ui::{
        text::{InputRow, centered_fixed, popup_block, set_cursor},
        theme::{heading_style, palette},
    },
};
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::Span,
    widgets::{Clear, Paragraph},
};

/// The columns of the borders and the padding of `popup_block`.
const FRAME_WIDTH: u16 = 4;

/// The height of the popup: 2 borders, 2 padding rows and the input row.
const HEIGHT: u16 = 5;

/// The share of the body width that the popup takes.
const WIDTH_PERCENT: u16 = 82;

/// Draws the insert line of the active date: the title and the input row.
pub(in crate::ui) fn draw_insert_line(
    frame: &mut Frame<'_>,
    app: &App,
    input: &TextField,
    body: Rect,
) {
    let width = popup_width(body);
    let (input_line, cursor) = input_row(input).line(width.saturating_sub(FRAME_WIDTH));
    let title = format!(" New event on {} ", app.active_date.format("%A, %-d %B %Y"));
    let paragraph = Paragraph::new(vec![input_line]);
    let area = centered_fixed(body, width, HEIGHT);
    frame.render_widget(Clear, area);
    let block = popup_block(&title);
    let inner = block.inner(area);
    frame.render_widget(paragraph.block(block), area);
    set_cursor(frame, inner, cursor);
}

/// Gives the columns of the typed line, so that the viewport sync scrolls it.
pub(in crate::ui) fn insert_line_input_width(input: &TextField, body: Rect) -> usize {
    input_row(input).field_width(popup_width(body).saturating_sub(FRAME_WIDTH))
}

/// Gives the width of the popup. Only the body sets it, so that the input keeps its width.
fn popup_width(body: Rect) -> u16 {
    (body.width.saturating_mul(WIDTH_PERCENT) / 100)
        .max(20)
        .min(body.width)
}

/// Builds the input row: the prompt and the typed line.
fn input_row(input: &TextField) -> InputRow<'_> {
    InputRow::new(
        Span::styled("> ", heading_style()),
        input,
        Style::default().fg(palette().text),
    )
}

#[cfg(test)]
mod tests;
