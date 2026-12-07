//! The status bar in the shape of the vim status line, drawn by `tuilibr::frame::draw_bar`:
//! the mode block and the next event at the left, the zoom, the date and the time at the right,
//! and the sync state at the right edge. The omnibox under it shows the question, the typed line
//! and the status text.

use super::super::text::time_text;
use crate::app::{App, GO_KEYS, Mode};
use crate::model::Event;
use jiff::SignedDuration;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Style},
    text::Span,
    widgets::Clear,
};
use tuilibr::frame::{self, BarView, ModeView, draw_bar, prefix_hint};
use tuilibr::time::bar_date;

/// The days after now in which the status bar looks for the next event.
const NEXT_EVENT_DAYS: i64 = 7;

/// Draws the status bar through the shared frame, so that agendr has the bar of the other apps.
pub(in crate::ui) fn draw_status_bar(frame: &mut Frame<'_>, app: &App, area: Rect) {
    // The texts change length often. The clear removes the glyphs of a longer text.
    frame.render_widget(Clear, area);
    // The bar has no mouse target, so the areas of the left parts stay unused.
    draw_bar(frame, bar_view(app), area, 0);
}

/// Fills the view of the bar from the app state once per draw.
fn bar_view(app: &App) -> BarView {
    let now = app.clock.zoned_now();
    BarView {
        mode: mode_view(app.mode()),
        left: next_event_span(app).into_iter().collect(),
        middle: go_hint(app).into_iter().collect(),
        right: vec![app.zoom.name().to_ascii_uppercase(), bar_date(&now)],
        time: time_text(app, &now),
        icons: vec![sync_icon(app)],
    }
}

/// Gives the which-key hint while `g` waits for its second key.
fn go_hint(app: &App) -> Option<frame::BarText> {
    if app.mode() != Mode::Normal || !app.waits_for_go_key() {
        return None;
    }
    prefix_hint(&GO_KEYS.map(|(row, _)| row), "g", frame::accent_bold())
}

/// Names the mode in the vim style. The modes of the Calendar Manager share one name.
const fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Normal => "NORMAL",
        Mode::InsertLine => "INSERT",
        Mode::Search => "SEARCH",
        Mode::Command => "COMMAND",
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

/// Gives the color of the mode block from the semantic families of a vim status line. It uses
/// only the ANSI palette, so that the terminal theme picks the shades.
const fn mode_color(mode: Mode) -> Color {
    match mode {
        Mode::Normal => Color::Red,
        Mode::InsertLine => Color::LightGreen,
        Mode::Search | Mode::DateJump => Color::Blue,
        Mode::Command => Color::Yellow,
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
        event.display_title()
    )))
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

#[cfg(test)]
mod tests;
