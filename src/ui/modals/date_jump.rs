use crate::text_field::TextField;
use crate::ui::text::{InputRow, centered_fixed, fit_into, popup_block, set_cursor};
use crate::ui::theme::palette;
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

/// The title of the popup.
const TITLE: &str = " Go to Date ";

/// Draws the date prompt with the formats that it accepts.
pub(in crate::ui) fn draw_date_jump(frame: &mut Frame<'_>, input: &TextField, body: Rect) {
    let area = date_jump_area(frame.area(), body);
    frame.render_widget(Clear, area);
    let block = popup_block(TITLE);
    let inner = block.inner(area);
    let (input_line, cursor) = input_row(input).line(inner.width);
    let text = vec![
        input_line,
        Line::from(Span::styled(
            "YYYY-MM-DD · DD.MM.YYYY · today · tomorrow",
            Style::default().fg(palette().muted),
        )),
    ];
    frame.render_widget(Paragraph::new(text).block(block), area);
    set_cursor(frame, inner, cursor);
}

/// Gives the columns of the date in the popup, so that the viewport sync scrolls it.
pub(in crate::ui) fn date_jump_input_width(
    input: &TextField,
    frame_area: Rect,
    body: Rect,
) -> usize {
    let inner = popup_block(TITLE).inner(date_jump_area(frame_area, body));
    input_row(input).field_width(inner.width)
}

/// The one rect of the popup, so that the draw and the input width agree.
fn date_jump_area(frame_area: Rect, body: Rect) -> Rect {
    fit_into(
        centered_fixed(
            frame_area,
            56.min(frame_area.width),
            7.min(frame_area.height),
        ),
        body,
    )
}

/// Builds the input row: the prompt and the typed date.
fn input_row(input: &TextField) -> InputRow<'_> {
    InputRow::new(
        Span::styled("Go to date: ", Style::default().fg(palette().muted)),
        input,
        Style::default().fg(palette().text),
    )
}
