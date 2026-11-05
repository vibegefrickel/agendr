use super::calendar_colors::CalendarColors;
use super::text::truncate_display_width;
use super::theme::{emphasis_style, palette, permission_color};
use crate::{
    app::{App, Mode},
    model::CalendarInfo,
};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

mod status_bar;

pub(super) use status_bar::draw_footer;

/// Draws the calendar list by account, with the color, the lock and the checkbox of each
/// calendar. The list scrolls until the selected row is visible.
pub(super) fn draw_sidebar(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let focused = app.mode() == Mode::Calendars;
    let block = Block::default()
        .borders(Borders::RIGHT)
        .border_style(Style::default().fg(if focused {
            palette().accent
        } else {
            palette().border
        }));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = vec![Line::from(Span::styled("Calendars", emphasis_style()))];
    let mut last_account = None::<&str>;
    let mut selected_line = 0;
    let colors = CalendarColors::new(&app.snapshot.calendars);
    for (index, calendar) in app.snapshot.calendars.iter().enumerate() {
        if last_account != Some(calendar.account.as_str()) {
            if last_account.is_some() {
                lines.push(Line::from(""));
            }
            lines.push(account_heading(&calendar.account));
            last_account = Some(&calendar.account);
        }
        if index == app.selected_calendar {
            selected_line = lines.len();
        }
        let selected = focused && index == app.selected_calendar;
        lines.push(calendar_row(
            calendar,
            colors.of(&calendar.id),
            selected,
            inner.width,
        ));
    }
    // Every line is one row, so the scroll brings the selected line to the last visible row at most.
    let scroll = u16::try_from(selected_line)
        .unwrap_or(u16::MAX)
        .saturating_sub(inner.height.saturating_sub(1));
    frame.render_widget(Paragraph::new(lines).scroll((scroll, 0)), inner);
}

/// Gives the muted heading of an account. A calendar without an account goes under "Other".
fn account_heading(account: &str) -> Line<'_> {
    Line::from(Span::styled(
        if account.is_empty() { "Other" } else { account },
        Style::default()
            .fg(palette().muted)
            .add_modifier(Modifier::BOLD),
    ))
}

/// Gives the row of one calendar. The row never wraps, so that one calendar is one row and the
/// scroll can count rows. The marker, the dot, the lock and the checkbox take 8 to 12 columns.
fn calendar_row(
    calendar: &CalendarInfo,
    color: Color,
    selected: bool,
    width: u16,
) -> Line<'static> {
    let lock_width = if calendar.is_writable { 0 } else { 4 };
    let title_width = usize::from(width).saturating_sub(8 + lock_width);
    Line::from(vec![
        Span::styled(
            if selected { "▶ " } else { "  " },
            Style::default().fg(palette().accent),
        ),
        Span::styled("● ", Style::default().fg(color)),
        Span::styled(
            truncate_display_width(&calendar.title, title_width),
            Style::default()
                .fg(palette().text)
                .add_modifier(if selected {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        ),
        Span::styled(
            if calendar.is_writable { "" } else { "  🔒" },
            Style::default().fg(palette().muted),
        ),
        Span::styled(
            if calendar.enabled { " [x]" } else { " [ ]" },
            Style::default().fg(permission_color(calendar.enabled)),
        ),
    ])
}

#[cfg(test)]
mod tests;
