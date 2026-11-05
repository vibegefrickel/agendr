use super::prompt_line;
use crate::{
    app::App,
    ui::{
        text::{centered, centered_fixed, fit_into, popup_block},
        theme::palette,
    },
};
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};

/// The rows of the popup: 2 borders, 2 padding rows, the input, a blank row and 3 warning rows.
const MIN_HEIGHT: u16 = 9;

/// Draws the insert line of the active date with the warnings of its preview.
pub(in crate::ui) fn draw_insert_line(frame: &mut Frame<'_>, app: &App, input: &str, body: Rect) {
    let sized = centered(frame.area(), 82, 30);
    // A small terminal gets enough rows for the warnings, not only the input.
    let height = sized.height.max(MIN_HEIGHT).min(frame.area().height);
    let area = fit_into(centered_fixed(frame.area(), sized.width, height), body);
    frame.render_widget(Clear, area);
    let preview = app.insert_line_preview();
    let mut lines = vec![prompt_line("> ", input), Line::from("")];
    lines.extend(
        preview
            .warnings
            .into_iter()
            .map(|warning| Line::from(Span::styled(warning, Style::default().fg(palette().error)))),
    );
    let title = format!(" New event on {} ", app.active_date.format("%A, %-d %B %Y"));
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: true })
            .block(popup_block(&title, " Esc cancel ", area)),
        area,
    );
}
