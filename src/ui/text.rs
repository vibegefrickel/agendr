use super::theme::{emphasis_style, heading_style, palette, selection_style};
use crate::app::{App, ClockZone, Zoom};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Weekday};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Padding, Paragraph},
};
use unicode_width::UnicodeWidthStr;

/// Gives the ISO week of a row that starts on `first_day`. A row that starts on Sunday takes
/// the week of its Monday, because the ISO week starts on Monday.
pub(super) fn iso_week_of_row(first_day: NaiveDate) -> u32 {
    let anchor = if first_day.weekday() == Weekday::Sun {
        first_day + Duration::days(1)
    } else {
        first_day
    };
    anchor.iso_week().week()
}

/// Measures a whole string like ratatui does. A sum over characters misses emoji sequences.
pub(super) fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// Gives the borderless view block, so that the grid fills the content area up to the separator.
pub(super) fn content_block() -> Block<'static> {
    Block::default().padding(Padding::horizontal(1))
}

/// Gives a bordered pane with a title for the Calendar Manager.
pub(super) fn bordered_content_block(title: Line<'static>) -> Block<'static> {
    Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(palette().border))
        .padding(Padding::horizontal(1))
}

/// Names the dates of the zoom level: one day, a range of days, a month or a year.
pub(super) fn date_title(app: &App) -> String {
    match app.zoom {
        Zoom::Agenda => format!("Agenda for {}", app.active_date.format("%A, %B %-d, %Y")),
        Zoom::Days(1) => app.active_date.format("%A, %B %-d, %Y").to_string(),
        Zoom::Days(_) | Zoom::Fortnight => {
            let (start, end) = app.view_range();
            format!(
                "{} – {}",
                start.with_timezone(&app.clock.zone()).format("%b %-d"),
                (end - Duration::seconds(1))
                    .with_timezone(&app.clock.zone())
                    .format("%b %-d, %Y")
            )
        }
        Zoom::Month => app.active_date.format("%B %Y").to_string(),
        Zoom::Year => app.active_date.format("%Y").to_string(),
    }
}

/// Gives the longest start of `text`, or its end if `from_end` is set, that is at most `limit`
/// columns wide. Each candidate is measured as a string, so that an emoji sequence keeps its width.
fn fitting_part(text: &str, limit: usize, from_end: bool) -> &str {
    let part = |boundary: usize| {
        if from_end {
            text.get(boundary..)
        } else {
            text.get(..boundary)
        }
        .unwrap_or_default()
    };
    let starts = text.char_indices().map(|(index, _)| index);
    let (mut fitting, candidates) = if from_end {
        (text.len(), starts.rev().collect::<Vec<_>>())
    } else {
        (0, starts.skip(1).chain([text.len()]).collect())
    };
    for boundary in candidates {
        if display_width(part(boundary)) > limit {
            break;
        }
        fitting = boundary;
    }
    part(fitting)
}

/// Cuts `text` to `max_width` columns and ends it with an ellipsis.
pub(super) fn truncate_display_width(text: &str, max_width: usize) -> String {
    if display_width(text) <= max_width {
        return text.to_owned();
    }
    if max_width == 0 {
        return String::new();
    }
    if max_width == 1 {
        return "…".into();
    }
    // A trailing joiner binds the ellipsis to the emoji.
    let start = fitting_part(text, max_width - 1, false).trim_end_matches('\u{200d}');
    format!("{start}…")
}

/// Gives the part of an edited value that fits `width` columns. The edit happens at the end,
/// so a long value shows its last line and drops the start. A `↵` marks earlier lines.
pub(super) fn tail_display_width(value: &str, width: u16) -> String {
    let line = value.rsplit('\n').next().unwrap_or_default();
    let marker = if line.len() < value.len() { "↵" } else { "" };
    let width = usize::from(width).saturating_sub(display_width(marker));
    if display_width(line) <= width {
        return format!("{marker}{line}");
    }
    if width == 0 {
        return marker.to_owned();
    }
    format!("{marker}…{}", fitting_part(line, width - 1, true))
}

/// Cuts a timeline label to `width` columns. A selection or bullet marker stays visible, because
/// a narrow Week column can be only a few cells wide.
pub(super) fn fit_timeline_label(label: &str, width: u16) -> String {
    let width = usize::from(width);
    if width == 0 {
        return String::new();
    }
    for marker in ["▶ ", "• "] {
        if let Some(title) = label.strip_prefix(marker) {
            let marker_width = display_width(marker);
            if width <= marker_width {
                return marker.chars().next().unwrap_or(' ').to_string();
            }
            return format!(
                "{marker}{}",
                truncate_display_width(title, width - marker_width)
            );
        }
    }
    truncate_display_width(label, width)
}

/// Wraps a label into the rows of its box. When the text needs more rows, the last row holds
/// the rest with an ellipsis, so that no title is cut without a sign.
pub(super) fn fit_label_lines(label: &str, width: u16, height: u16) -> Vec<String> {
    let width = usize::from(width);
    let height = usize::from(height);
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let mut lines = wrap_words(label, width);
    if lines.len() > height {
        let rest = lines.split_off(height - 1).join(" ");
        lines.push(truncate_display_width(&rest, width));
    }
    lines
}

/// Builds the label of a form row. The selected row uses the accent color.
pub(super) fn form_label(label: &str, selected: bool) -> Paragraph<'static> {
    Paragraph::new(format!("{label}:")).style(if selected {
        heading_style()
    } else {
        Style::default().fg(palette().muted)
    })
}

/// Builds the value of a form row. The selected row is reversed.
pub(super) fn form_value(value: String, selected: bool) -> Paragraph<'static> {
    Paragraph::new(value).style(if selected {
        selection_style()
    } else {
        Style::default().fg(palette().text)
    })
}

/// The rows of a popup block around its content: the two borders and the vertical padding.
const POPUP_FRAME_ROWS: u16 = 4;

/// Drops the vertical padding of a popup that is too short for it, so that no content row is lost.
pub(super) fn popup_padding(area_height: u16, content_rows: u16) -> Padding {
    if area_height >= content_rows.saturating_add(POPUP_FRAME_ROWS) {
        Padding::uniform(1)
    } else {
        Padding::horizontal(1)
    }
}

/// Gives the frame of a popup in `area`. The bottom hint shortens to the width of the popup.
pub(super) fn popup_block(title: &str, bottom: &str, area: Rect) -> Block<'static> {
    let mut block = Block::default()
        .title(title.to_owned())
        .borders(Borders::ALL)
        .border_style(Style::default().fg(palette().accent))
        .style(Style::default().fg(palette().text))
        .padding(Padding::uniform(1));
    // A blank hint draws no title gap in the bottom border.
    if !bottom.trim().is_empty() {
        let hint = fit_hint(bottom, usize::from(area.width.saturating_sub(2)));
        block = block.title_bottom(Line::from(hint).alignment(Alignment::Center));
    }
    block
}

/// Shortens a hint of " · " items to `width` columns. It drops the first items, because the
/// last items (such as "Esc close") are the most important. One item that is too wide truncates.
pub(super) fn fit_hint(hint: &str, width: usize) -> String {
    if display_width(hint) <= width {
        return hint.to_owned();
    }
    let mut items = hint.trim().split(" · ").collect::<Vec<_>>();
    while items.len() > 1 {
        items.remove(0);
        let text = format!(" {} ", items.join(" · "));
        if display_width(&text) <= width {
            return text;
        }
    }
    truncate_display_width(&format!(" {} ", items.join(" · ")), width)
}

/// Moves a popup that overlaps the edges of the body into `bounds`, and shortens it to fit.
pub(super) fn fit_into(popup: Rect, bounds: Rect) -> Rect {
    if popup.y >= bounds.y && popup.bottom() <= bounds.bottom() {
        return popup;
    }
    let height = popup.height.min(bounds.height);
    Rect::new(
        popup.x,
        bounds.y + (bounds.height - height) / 2,
        popup.width,
        height,
    )
}

/// The advice that a view shows when the terminal is too small for its grid.
pub(super) const TOO_SMALL_HINT: &str = "Resize to at least 80×24";

/// Breaks `text` at spaces into lines of at most `width` columns. A longer word is truncated.
pub(super) fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let word = truncate_display_width(word, width);
        if line.is_empty() {
            line = word;
        } else if display_width(&line) + 1 + display_width(&word) <= width {
            line.push(' ');
            line.push_str(&word);
        } else {
            lines.push(std::mem::replace(&mut line, word));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Centers a bold title and a muted subtitle in `area`, wrapped to its width.
pub(super) fn draw_empty(frame: &mut Frame<'_>, area: Rect, title: &str, subtitle: &str) {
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
pub(super) fn detail_line(label: &str, value: &str, color: Color) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!("{label:<13} "),
            Style::default().fg(palette().muted),
        ),
        Span::styled(value.to_owned(), Style::default().fg(color)),
    ])
}

pub(super) fn format_alarm(alarm: &crate::model::Alarm, zone: ClockZone) -> String {
    if let Some(seconds) = alarm.relative_seconds {
        let seconds = seconds.abs();
        if seconds % 86400 == 0 {
            format!("{} day(s) before", seconds / 86400)
        } else if seconds % 3600 == 0 {
            format!("{} hour(s) before", seconds / 3600)
        } else {
            format!("{} minute(s) before", seconds / 60)
        }
    } else {
        alarm
            .absolute_date
            .map(|date| {
                date.with_timezone(&zone)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_default()
    }
}

pub(super) fn time_text(app: &App, time: &DateTime<ClockZone>) -> String {
    if app.config.time_format.eq_ignore_ascii_case("12h") {
        time.format("%-I:%M %p").to_string()
    } else {
        time.format("%H:%M").to_string()
    }
}

pub(super) fn hour_text(app: &App, hour: u32) -> String {
    if app.config.time_format.eq_ignore_ascii_case("12h") {
        let suffix = if hour < 12 { "AM" } else { "PM" };
        let display = match hour % 12 {
            0 => 12,
            value => value,
        };
        format!("{display:>2} {suffix}")
    } else {
        format!("{hour:02}:00")
    }
}

pub(super) fn centered(area: Rect, width_percent: u16, height_percent: u16) -> Rect {
    let width = area
        .width
        .saturating_mul(width_percent)
        .saturating_div(100)
        .max(20);
    let height = area
        .height
        .saturating_mul(height_percent)
        .saturating_div(100)
        .max(6);
    centered_fixed(area, width.min(area.width), height.min(area.height))
}

pub(super) fn centered_fixed(area: Rect, width: u16, height: u16) -> Rect {
    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width.min(area.width),
        height.min(area.height),
    )
}

#[cfg(test)]
mod tests;
