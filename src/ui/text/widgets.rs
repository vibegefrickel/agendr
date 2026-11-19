//! The blocks, rows and empty states that several views share.

use super::wrap_words;
use crate::ui::theme::{emphasis_style, heading_style, palette, selection_style};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Padding, Paragraph},
};

/// Gives the borderless view block, so that the grid fills the content area up to the separator.
pub(in crate::ui) fn content_block() -> Block<'static> {
    Block::default().padding(Padding::horizontal(1))
}

/// Gives a bordered pane with a title for the Calendar Manager.
pub(in crate::ui) fn bordered_content_block(title: Line<'static>) -> Block<'static> {
    Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(palette().border))
        .padding(Padding::horizontal(1))
}

/// Builds the label of a form row. The selected row uses the accent color.
pub(in crate::ui) fn form_label(label: &str, selected: bool) -> Paragraph<'static> {
    Paragraph::new(format!("{label}:")).style(if selected {
        heading_style()
    } else {
        Style::default().fg(palette().muted)
    })
}

/// Builds the value of a form row. The selected row takes the reversed style.
pub(in crate::ui) fn form_value(value: String, selected: bool) -> Paragraph<'static> {
    Paragraph::new(value).style(if selected {
        selection_style()
    } else {
        Style::default().fg(palette().text)
    })
}

/// The advice of a view whose grid does not fit the terminal.
pub(in crate::ui) const TOO_SMALL_HINT: &str = "Resize to at least 80×24";

/// Centers a bold title and a muted subtitle in `area`, wrapped to its width.
pub(in crate::ui) fn draw_empty(frame: &mut Frame<'_>, area: Rect, title: &str, subtitle: &str) {
    if area.height < 2 || area.width == 0 {
        return;
    }
    let width = usize::from(area.width);
    let title_style = emphasis_style();
    let subtitle_style = Style::default().fg(palette().muted);
    let lines = wrap_words(title, width)
        .into_iter()
        .map(|line| Line::from(Span::styled(line, title_style)))
        .chain(
            wrap_words(subtitle, width)
                .into_iter()
                .map(|line| Line::from(Span::styled(line, subtitle_style))),
        )
        .take(usize::from(area.height))
        .collect::<Vec<_>>();
    let height = u16::try_from(lines.len()).unwrap_or(area.height);
    frame.render_widget(
        Paragraph::new(lines).alignment(Alignment::Center),
        Rect::new(
            area.x,
            area.y + (area.height - height) / 2,
            area.width,
            height,
        ),
    );
}

/// Gives a label and its value. The label column is 14 wide, and a longer label keeps one space.
pub(in crate::ui) fn detail_line(label: &str, value: &str, color: Color) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!("{label:<13} "),
            Style::default().fg(palette().muted),
        ),
        Span::styled(value.to_owned(), Style::default().fg(color)),
    ])
}

/// The columns of the two borders and the two padding cells of a `dialog_box`.
pub(in crate::ui) const DIALOG_FRAME: u16 = 4;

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
