//! The footer as the status line and the command line of vim. The status bar holds the mode
//! block, the middle groups (the selected day, the next event and the status text while the
//! message line cannot show it) and at the right edge the zoom, the date with the time and the
//! sync text. The message line under it shows the typed query or the status text.

use super::super::calendar_manager::calendar_manager_help;
use super::super::key_hints::PALETTE_KEY;
use super::super::text::{display_width, tail_display_width, time_text, truncate_display_width};
use super::super::theme::palette;
use crate::app::{App, Modal, Mode, PaletteCommand, VisibleStatus};
use crate::model::Event;

use chrono::{Datelike as _, Duration, Utc};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

/// Separates the groups of the middle and of the right edge.
const SEPARATOR: &str = " · ";
/// The prompt of the message line before a typed query.
const PROMPT: &str = "❯ ";
/// Below this width, the mode block shows only the first letter of the mode.
const NARROW_BELOW: u16 = 60;
/// The days after now in which the status bar looks for the next event.
const NEXT_EVENT_DAYS: i64 = 7;

/// Draws the status bar over its ground and the message line without a ground under it.
pub(in crate::ui) fn draw_footer(frame: &mut Frame<'_>, app: &App, area: Rect) {
    // The texts change length often. The clear removes the glyphs of a longer text.
    frame.render_widget(Clear, area);
    let bar = Rect {
        height: area.height.min(1),
        ..area
    };
    frame.render_widget(
        Paragraph::new(status_bar(app, area.width)).style(ground()),
        bar,
    );
    if area.height > 1 {
        let message = Rect {
            y: area.y + 1,
            height: 1,
            ..area
        };
        frame.render_widget(Paragraph::new(message_line(app, area.width)), message);
    }
}

/// The ground of the status bar: ANSI black, which a theme sets one step above the background,
/// with ANSI white, the secondary text. Not the bright black: most themes dim text with it, and
/// the contrast of a text on it is too low.
fn ground() -> Style {
    Style::default().fg(Color::Gray).bg(Color::Black)
}

/// The style of the right edge: ANSI bright white, the main text color of the theme.
fn right_style() -> Style {
    Style::default().fg(Color::White)
}

/// Names the mode in the vim style. The Calendar Manager modes share the sidebar name.
fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Normal => "NORMAL",
        Mode::InsertLine => "INSERT",
        Mode::Search => "SEARCH",
        Mode::Palette => "COMMAND",
        Mode::DateJump => "DATE",
        Mode::Details => "DETAILS",
        Mode::Form => "EDIT",
        Mode::Help => "HELP",
        Mode::Calendars
        | Mode::CalendarManager
        | Mode::CalendarManagerDetails
        | Mode::CalendarCreate
        | Mode::CalendarRename
        | Mode::CalendarColor => "CALENDARS",
        Mode::CalendarDeleteConfirm
        | Mode::DiscardConfirm
        | Mode::Delete
        | Mode::RecurringEditScope
        | Mode::RecurringDeleteScope => "CONFIRM",
    }
}

/// Gives the color of the mode block from the semantic families of a vim status line. Only the
/// ANSI palette, so that the terminal theme picks the shades.
fn mode_color(mode: Mode) -> Color {
    match mode {
        Mode::Normal => Color::Red,
        Mode::InsertLine => Color::LightGreen,
        Mode::Search | Mode::DateJump => Color::Blue,
        Mode::Palette => Color::Yellow,
        Mode::Details
        | Mode::Form
        | Mode::Help
        | Mode::Calendars
        | Mode::CalendarManager
        | Mode::CalendarManagerDetails
        | Mode::CalendarCreate
        | Mode::CalendarRename
        | Mode::CalendarColor => Color::LightCyan,
        Mode::CalendarDeleteConfirm
        | Mode::DiscardConfirm
        | Mode::Delete
        | Mode::RecurringEditScope
        | Mode::RecurringDeleteScope => Color::LightRed,
    }
}

/// Gives the mode block: the terminal background on the mode color, one space on each side,
/// and only the first letter on a narrow screen.
fn mode_block(mode: Mode, width: u16) -> Span<'static> {
    let name = mode_name(mode);
    let text = if width < NARROW_BELOW {
        format!(" {} ", name.chars().next().unwrap_or(' '))
    } else {
        format!(" {name} ")
    };
    let text = truncate_display_width(&text, usize::from(width));
    // The reset background keeps the ground of the bar out of the reversed block.
    Span::styled(
        text,
        Style::default()
            .fg(mode_color(mode))
            .bg(Color::Reset)
            .add_modifier(Modifier::REVERSED | Modifier::BOLD),
    )
}

/// One group of the bar with its style.
type Group = (String, Style);

/// Gives the groups of the middle, from left to right. A short bar drops them from the end.
fn middle_groups(app: &App) -> Vec<Group> {
    let today = app.clock.today();
    let mut groups = Vec::new();
    if app.active_date != today {
        let format = if app.active_date.year() == today.year() {
            "%a %-d %b"
        } else {
            "%a %-d %b %Y"
        };
        groups.push((
            format!("sel {}", app.active_date.format(format)),
            Style::default(),
        ));
    }
    if let Some(event) = next_event(app) {
        let start = event.start.with_timezone(&app.clock.zone());
        let day = if start.date_naive() == today {
            String::new()
        } else {
            format!("{} ", start.format("%a"))
        };
        groups.push((
            format!("NEXT: {day}{} {}", time_text(app, &start), event.title),
            Style::default(),
        ));
    }
    if query_echo(app).is_some()
        && let Some(status) = app.visible_message()
    {
        groups.push(status_group(status, Style::default()));
    }
    groups
}

/// Gives the text and the style of a notice or an error. A notice takes `notice_style`.
fn status_group(status: VisibleStatus<'_>, notice_style: Style) -> Group {
    match status {
        VisibleStatus::Error(text) => (text.to_owned(), Style::default().fg(Color::Red)),
        VisibleStatus::Notice(text) | VisibleStatus::Backend { text, .. } => {
            (text.to_owned(), notice_style)
        }
    }
}

/// Finds the first timed event of an enabled calendar that starts after now, within 7 days.
/// An all-day event has no start time, so it is never the next event.
fn next_event(app: &App) -> Option<&Event> {
    let now = app.clock.zoned_now().with_timezone(&Utc);
    let end = now + Duration::days(NEXT_EVENT_DAYS);
    app.snapshot
        .events
        .iter()
        .filter(|event| {
            !event.all_day
                && event.start > now
                && event.start <= end
                && app
                    .calendar(&event.calendar_id)
                    .is_some_and(|calendar| calendar.enabled)
        })
        .min_by_key(|event| (event.start, event.end))
}

/// Gives the groups of the right edge: the zoom, the date with the time, then the sync text. A
/// range or backend state replaces the sync text, and a failure shows in the error color.
fn right_groups(app: &App) -> Vec<Group> {
    let now = app.clock.zoned_now();
    let when = format!("{} {}", now.format("%a %-d %b"), time_text(app, &now));
    let sync = match app.backend_status() {
        Some((text, true)) => (text, Style::default().fg(Color::Red)),
        // The sync text names a sync itself. Other work in progress replaces it.
        Some((text, false)) if !app.backend.syncing => (text, right_style()),
        _ => (sync_text(app), right_style()),
    };
    vec![
        (app.zoom.name().to_ascii_uppercase(), right_style()),
        (when, right_style()),
        (sync.0.to_owned(), sync.1),
    ]
}

/// Gives the sync state text at the right end of the status bar.
fn sync_text(app: &App) -> &'static str {
    if app.backend.syncing {
        "↻ Syncing…"
    } else if let Some(updated) = app.snapshot.updated_at {
        let age = app.clock.zoned_now().signed_duration_since(updated);
        if age.num_minutes() < 1 {
            "✓ Updated now"
        } else {
            "✓ Cached"
        }
    } else {
        "○ Offline cache"
    }
}

/// Gives the columns of the groups with one space on each side and the separators.
fn groups_width(groups: &[Group]) -> usize {
    if groups.is_empty() {
        return 0;
    }
    let texts = groups
        .iter()
        .map(|(text, _)| display_width(text))
        .sum::<usize>();
    texts + display_width(SEPARATOR) * (groups.len() - 1) + 2
}

/// Gives the spans of the groups in `room` columns, with one space on each side. The text after
/// the first `room - 2` columns is cut by display width. The spaces and the separators take
/// `base`.
fn group_spans(groups: &[Group], room: usize, base: Style) -> Vec<Span<'static>> {
    if groups.is_empty() || room < 2 {
        return Vec::new();
    }
    let mut free = room - 2;
    let mut spans = vec![Span::styled(" ", base)];
    for (index, (text, style)) in groups.iter().enumerate() {
        if index > 0 {
            if free <= display_width(SEPARATOR) {
                break;
            }
            free -= display_width(SEPARATOR);
            spans.push(Span::styled(SEPARATOR, base));
        }
        let text = truncate_display_width(text, free);
        free = free.saturating_sub(display_width(&text));
        spans.push(Span::styled(text, *style));
        if free == 0 {
            break;
        }
    }
    spans.push(Span::styled(" ", base));
    spans
}

/// Fits the groups into `room`: the last groups go first, and the first group stays, cut if it
/// must. At the right edge, the zoom stays.
fn fit_groups(mut groups: Vec<Group>, room: usize, base: Style) -> Vec<Span<'static>> {
    while groups.len() > 1 && groups_width(&groups) > room {
        groups.pop();
    }
    group_spans(&groups, room, base)
}

/// Gives the columns of the spans.
fn spans_width(spans: &[Span<'_>]) -> usize {
    spans.iter().map(|span| display_width(&span.content)).sum()
}

/// Builds the status bar: the mode block, the middle and the right edge. The right edge gives
/// up the sync text when the middle does not fit whole. It keeps the zoom and the time as long
/// as it can, and the zoom longest.
fn status_bar(app: &App, width: u16) -> Line<'static> {
    let block = mode_block(app.mode(), width);
    let room = usize::from(width).saturating_sub(display_width(&block.content));
    let middle = middle_groups(app);
    let right = right_groups(app);
    let zoom_and_time = groups_width(&right[..2]);
    let right = fit_groups(
        right,
        room.saturating_sub(groups_width(&middle))
            .max(zoom_and_time)
            .min(room),
        right_style(),
    );
    let middle = fit_groups(
        middle,
        room.saturating_sub(spans_width(&right)),
        Style::default(),
    );
    let gap = room.saturating_sub(spans_width(&middle) + spans_width(&right));
    let mut spans = vec![block];
    spans.extend(middle);
    spans.push(Span::raw(" ".repeat(gap)));
    spans.extend(right);
    Line::from(spans)
}

/// Gives the prefix and the text of the open query: the palette, the search or the date jump.
fn query_echo(app: &App) -> Option<(&'static str, &str)> {
    match app.modal() {
        Some(Modal::Palette(list)) => Some((PALETTE_KEY, list.query.as_str())),
        Some(Modal::Search(list)) => Some((PaletteCommand::Search.key_hint(), list.query.as_str())),
        Some(Modal::DateJump(input)) => Some(("", input.as_str())),
        _ => None,
    }
}

/// Builds the message line: the typed query after the prompt, else the notice or the error,
/// else the actions of the Calendar Manager.
fn message_line(app: &App, width: u16) -> Line<'static> {
    let columns = usize::from(width);
    let text_style = Style::default().fg(palette().text);
    if let Some((prefix, query)) = query_echo(app) {
        let lead = format!("{PROMPT}{prefix}");
        // The edit happens at the end, so a long query shows its end.
        let query_width = columns.saturating_sub(display_width(&lead));
        let query = tail_display_width(query, u16::try_from(query_width).unwrap_or(u16::MAX));
        return Line::from(Span::styled(
            truncate_display_width(&format!("{lead}{query}"), columns),
            text_style,
        ));
    }
    if let Some(status) = app.visible_message() {
        let (text, style) = status_group(status, text_style);
        return Line::from(Span::styled(truncate_display_width(&text, columns), style));
    }
    if app.mode() == Mode::CalendarManager {
        // The actions depend on the selected calendar and the backend, so they show here.
        return Line::from(Span::styled(
            truncate_display_width(calendar_manager_help(app).trim(), columns),
            Style::default().fg(Color::Gray),
        ));
    }
    Line::default()
}

#[cfg(test)]
mod tests;
