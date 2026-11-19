use crate::ui::text::{InputRow, set_cursor};
use crate::ui::theme::palette;
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};
use tuilibr::frame::{dialog_box, dialog_rect};
use tuilibr::text_field::TextField;

/// The title of the box.
const TITLE: &str = "Go to Date";

/// The size of the box: the input row and the formats, the padding and the borders.
const SIZE: (u16, u16) = (56, 6);

/// The hint at the bottom of the box.
const HINT: &str = "Enter jump · Esc cancel";

/// Draws the date prompt with the formats that it accepts.
pub(in crate::ui) fn draw_date_jump(frame: &mut Frame<'_>, input: &TextField, body: Rect) {
    let inner = dialog_box(frame, body, TITLE, SIZE, Some(HINT));
    let (input_line, cursor) = input_row(input).line(inner.width);
    let text = vec![
        input_line,
        Line::from(Span::styled(
            "YYYY-MM-DD · DD.MM.YYYY · today · tomorrow",
            Style::default().fg(palette().muted),
        )),
    ];
    frame.render_widget(Paragraph::new(text), inner);
    set_cursor(frame, inner, cursor);
}

/// Gives the columns of the date in the box, so that the viewport sync scrolls it.
pub(in crate::ui) fn date_jump_input_width(input: &TextField, body: Rect) -> usize {
    input_row(input).field_width(dialog_rect(body, SIZE).width)
}

/// Builds the input row: the prompt and the typed date.
fn input_row(input: &TextField) -> InputRow<'_> {
    InputRow::new(
        Span::styled("Go to date: ", Style::default().fg(palette().muted)),
        input,
        Style::default().fg(palette().text),
    )
}
