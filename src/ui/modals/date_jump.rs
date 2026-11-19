use crate::ui::text::input_view;
use crate::ui::theme::palette;
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};
use tuilibr::frame::{TextFieldView, dialog_box, dialog_rect, draw_text_field, text_field_width};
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
    draw_text_field(frame, inner, &input_row(input));
    let formats = Line::from(Span::styled(
        "YYYY-MM-DD · DD.MM.YYYY · today · tomorrow",
        Style::default().fg(palette().muted),
    ));
    let below = Rect {
        y: inner.y.saturating_add(1),
        height: inner.height.saturating_sub(1),
        ..inner
    };
    frame.render_widget(Paragraph::new(formats), below);
}

/// Gives the columns of the date in the box, so that the viewport sync scrolls it.
pub(in crate::ui) fn date_jump_input_width(input: &TextField, body: Rect) -> usize {
    text_field_width(dialog_rect(body, SIZE), &input_row(input).prefix)
}

/// Builds the input row: the prompt and the typed date.
fn input_row(input: &TextField) -> TextFieldView<'_> {
    input_view(
        Span::styled("Go to date: ", Style::default().fg(palette().muted)),
        input,
        Style::default().fg(palette().text),
    )
}
