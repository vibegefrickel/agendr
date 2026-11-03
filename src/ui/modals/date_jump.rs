use crate::ui::text::{centered_fixed, fit_into, popup_block};
use crate::ui::theme::palette;
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

/// Draws the date prompt with the formats that it accepts.
pub(in crate::ui) fn draw_date_jump(frame: &mut Frame<'_>, input: &str, body: Rect) {
    let area = fit_into(
        centered_fixed(
            frame.area(),
            56.min(frame.area().width),
            7.min(frame.area().height),
        ),
        body,
    );
    frame.render_widget(Clear, area);
    let text = vec![
        Line::from(vec![
            Span::styled("Go to date: ", Style::default().fg(palette().muted)),
            Span::styled(input.to_owned(), Style::default().fg(palette().text)),
            Span::styled("█", Style::default().fg(palette().accent)),
        ]),
        Line::from(Span::styled(
            "YYYY-MM-DD · DD.MM.YYYY · today · tomorrow",
            Style::default().fg(palette().muted),
        )),
    ];
    frame.render_widget(
        Paragraph::new(text).block(popup_block(
            " Go to Date ",
            " Enter apply · Esc cancel ",
            area,
        )),
        area,
    );
}
