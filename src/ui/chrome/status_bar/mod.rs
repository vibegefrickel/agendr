//! The footer: one status bar in the shape of the vim status line, drawn by
//! `tuilibr::frame::draw_bar`. The mode block, the next event at the left, the status text and
//! the typed query in the middle, the zoom, the date and the time at the right, and the sync
//! state at the right edge.

use super::super::modals::PALETTE_KEY;
use super::super::text::time_text;
use super::super::theme::palette;
use crate::app::{App, Modal, Mode, PaletteCommand, VisibleStatus};
use crate::model::Event;
use jiff::SignedDuration;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::Span,
    widgets::Clear,
};
use tuilibr::frame::{BarText, BarView, ModeView, draw_bar, draw_question};

/// The days after now in which the status bar looks for the next event.
const NEXT_EVENT_DAYS: i64 = 7;

/// Draws the question row while a question is open, else the status bar, through the shared frame, so that agendr has the bar of the other apps.
pub(in crate::ui) fn draw_footer(frame: &mut Frame<'_>, app: &App, area: Rect) {
    // The texts change length often. The clear removes the glyphs of a longer text.
    frame.render_widget(Clear, area);
    // A question takes the whole row, so the bar waits until the user answers.
    if let Some(question) = app.question() {
        draw_question(frame, area, &question.view());
        return;
    }
    // The bar has no mouse target, so the areas of the left parts stay unused.
    draw_bar(frame, bar_view(app), area, 0);
}

/// Fills the view of the bar from the app state once per draw.
fn bar_view(app: &App) -> BarView {
    let now = app.clock.zoned_now();
    BarView {
        mode: mode_view(app.mode()),
        left: next_event_span(app)
            // The bar fits the left part before the middle, so the next event gives its room to
            // a message for its 8 s and to an open query.
            .filter(|_| app.visible_message().is_none() && query_echo(app).is_none())
            .into_iter()
            .collect(),
        middle: middle_texts(app),
        right: vec![
            app.zoom.name().to_ascii_uppercase(),
            now.strftime("%a %-d %b").to_string(),
        ],
        time: time_text(app, &now),
        icons: vec![sync_icon(app)],
    }
}

/// Names the mode in the vim style. The modes of the Calendar Manager share one name.
fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Normal => "NORMAL",
        Mode::InsertLine => "INSERT",
        Mode::Search => "SEARCH",
        Mode::Palette => "COMMAND",
        Mode::DateJump => "DATE",
        Mode::Form => "EDIT",
        Mode::View => "VIEW",
        Mode::Help => "HELP",
        Mode::CalendarManager | Mode::CalendarDetails | Mode::CalendarCreate => "CALENDARS",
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
        Mode::Form
        | Mode::View
        | Mode::Help
        | Mode::CalendarManager
        | Mode::CalendarDetails
        | Mode::CalendarCreate => Color::LightCyan,
        Mode::CalendarDeleteConfirm
        | Mode::DiscardConfirm
        | Mode::Delete
        | Mode::RecurringEditScope
        | Mode::RecurringDeleteScope => Color::LightRed,
    }
}

/// Gives the mode block with its full name, its first letter for a narrow bar and its color.
fn mode_view(mode: Mode) -> ModeView {
    let name = mode_name(mode);
    ModeView {
        name: name.to_owned(),
        short_name: name.chars().take(1).collect(),
        color: mode_color(mode),
    }
}

/// Gives the next event as the left part: its weekday if it is not today, its time and title.
fn next_event_span(app: &App) -> Option<Span<'static>> {
    let event = next_event(app)?;
    let start = event.start.to_zoned_datetime(app.clock.zone());
    let day = if start.date() == app.clock.today() {
        String::new()
    } else {
        format!("{} ", start.strftime("%a"))
    };
    Some(Span::raw(format!(
        " NEXT: {day}{} {} ",
        time_text(app, &start),
        event.title
    )))
}

/// Gives the middle: the typed query of an open prompt first, so that a long message never
/// hides it, then the notice or the error.
fn middle_texts(app: &App) -> Vec<BarText> {
    let mut middle = Vec::with_capacity(2);
    if let Some((prefix, query)) = query_echo(app) {
        middle.push(BarText {
            parts: vec![format!("{prefix}{query}")],
            style: Style::default(),
            keep_end: true,
        });
    }
    if let Some(status) = app.visible_message() {
        middle.push(status_text(status));
    }
    middle
}

/// Gives a notice in the text color and an error in red.
fn status_text(status: VisibleStatus<'_>) -> BarText {
    let (text, style) = match status {
        VisibleStatus::Error(text) => (text, Style::default().fg(Color::Red)),
        VisibleStatus::Notice(text) | VisibleStatus::Backend { text, .. } => {
            (text, Style::default().fg(palette().text))
        }
    };
    BarText {
        parts: vec![text.to_owned()],
        style,
        keep_end: false,
    }
}

/// Finds the first timed event of an enabled calendar that starts after now, within 7 days.
/// An all-day event has no start time, so it is never the next event.
fn next_event(app: &App) -> Option<&Event> {
    let now = app.clock.zoned_now().timestamp();
    let end = now + SignedDuration::from_hours(NEXT_EVENT_DAYS * 24);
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

/// Gives the sync state at the right edge: green while all is well and red on a failure. A
/// range or backend state replaces the sync text.
fn sync_icon(app: &App) -> Span<'static> {
    let (text, failed) = match app.backend_status() {
        Some((text, true)) => (text, true),
        // The sync text names a sync itself. Other work in progress replaces it.
        Some((text, false)) if !app.backend.syncing => (text, false),
        _ => (sync_text(app), false),
    };
    let color = if failed { Color::Red } else { Color::Green };
    Span::styled(format!(" {text} "), Style::default().fg(color))
}

/// Gives the sync state text at the right end of the status bar.
fn sync_text(app: &App) -> &'static str {
    if app.backend.syncing {
        "↻ Syncing…"
    } else if let Some(updated) = app.snapshot.updated_at {
        let age = app.clock.zoned_now().timestamp().duration_since(updated);
        if age.as_mins() < 1 {
            "✓ Updated now"
        } else {
            "✓ Cached"
        }
    } else {
        "○ Offline cache"
    }
}

/// Gives the prefix and the text of the open query: the palette, the search or the date jump.
fn query_echo(app: &App) -> Option<(&'static str, &str)> {
    match app.modal() {
        Some(Modal::Palette(list)) => Some((PALETTE_KEY, list.query.text())),
        Some(Modal::Search(list)) => Some((PaletteCommand::Search.key_hint(), list.query.text())),
        Some(Modal::DateJump(input)) => Some(("", input.text())),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
