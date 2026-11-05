use super::calendar_colors::calendar_colors;
use super::calendar_manager::calendar_manager_help;
use super::key_hints::{
    DATE_HINT, DAY_WEEK_HINT, FORM_HINT, HELP_KEY, RECURRING_SCOPE_HINT, SELECT_HINT, ZOOM_HINT,
    event_action_hint, global_hint,
};
use super::text::{date_title, display_width, truncate_display_width};
use super::theme::{emphasis_style, palette};
use crate::app::{App, Mode, PaletteCommand, VisibleStatus, Zoom};

use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph},
};

/// The columns right of the sync text.
const SYNC_RIGHT_PADDING: usize = 1;
/// The minimum columns between the hint and the sync text.
const SYNC_GAP_COLUMNS: usize = 1;

/// Gives the sync state text at the right end of the status line.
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

pub(super) fn draw_footer(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let line = footer_line(app, area.width);
    // The footer text changes length often. The clear removes the glyphs of a longer text.
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(line).block(
            Block::default()
                .borders(Borders::TOP)
                .border_style(Style::default().fg(palette().border_muted)),
        ),
        area,
    );
}

/// Builds the status line: a visible status fills it, else the hint and the sync text share it.
fn footer_line(app: &App, width: u16) -> Line<'static> {
    let line_width = usize::from(width);
    let width = line_width.saturating_sub(2);
    if let Some(status) = app.visible_status() {
        let (text, color) = match status {
            VisibleStatus::Error(text) => (text, palette().error),
            VisibleStatus::Backend { text, failed } => (
                text,
                if failed {
                    palette().error
                } else {
                    palette().accent
                },
            ),
            VisibleStatus::Notice(text) => (text, palette().success),
        };
        return Line::from(Span::styled(
            format!(" {}", truncate_display_width(text, width.saturating_sub(1))),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ));
    }
    let hint = footer_hint(app);
    let prefix = footer_prefix(app, width);
    let sync = sync_text(app);
    let sync_columns = display_width(sync) + SYNC_GAP_COLUMNS + SYNC_RIGHT_PADDING;
    let sync = (sync_columns < line_width).then_some(sync);
    // The hint starts after the leading space and the prefix. Without the sync text, the right
    // margin stays 2 columns wide.
    let reserved = 1 + display_width(&prefix) + sync.map_or(2, |_| sync_columns);
    let hint = truncate_display_width(&hint, line_width.saturating_sub(reserved));
    let muted = Style::default().fg(palette().muted);
    let left = format!(" {prefix}{hint}");
    let Some(sync) = sync else {
        return Line::from(Span::styled(left, muted));
    };
    let gap =
        line_width.saturating_sub(display_width(&left) + display_width(sync) + SYNC_RIGHT_PADDING);
    Line::from(vec![
        Span::styled(left, muted),
        Span::raw(" ".repeat(gap)),
        Span::styled(format!("{sync}{}", " ".repeat(SYNC_RIGHT_PADDING)), muted),
    ])
}

/// Gives the view context before the hint. A narrow line drops it to keep room for the hint.
fn footer_prefix(app: &App, width: usize) -> String {
    if width >= 120 {
        format!(
            " {} · {} calendars · ",
            view_context(app),
            app.snapshot
                .calendars
                .iter()
                .filter(|calendar| calendar.enabled)
                .count(),
        )
    } else if width >= 96 {
        format!(" {} · ", view_context(app))
    } else {
        String::new()
    }
}

/// Names the zoom level and its dates once. The Agenda title already names the level.
fn view_context(app: &App) -> String {
    match app.zoom {
        Zoom::Agenda => date_title(app),
        Zoom::Days(_) | Zoom::Fortnight | Zoom::Month | Zoom::Year => format!(
            "{} · {}",
            app.zoom.name().to_ascii_uppercase(),
            date_title(app)
        ),
    }
}

fn footer_hint(app: &App) -> String {
    match app.mode() {
        Mode::Normal => {
            let global = global_hint();
            match app.zoom {
                // The time grid scrolls with PgUp and PgDn. The Help names these keys, because
                // the footer needs the room for the global keys.
                Zoom::Agenda | Zoom::Days(_) => {
                    format!("{SELECT_HINT} · {DATE_HINT} · {ZOOM_HINT} · {global}")
                }
                Zoom::Fortnight | Zoom::Month => {
                    format!("{DAY_WEEK_HINT} · Tab event · {ZOOM_HINT} · {global}")
                }
                Zoom::Year => format!("{DAY_WEEK_HINT} · Enter 7 days · {ZOOM_HINT} · {global}"),
            }
        }
        Mode::Calendars => format!(
            "j/k calendar · Space visibility · {} / Esc return · {HELP_KEY} help",
            PaletteCommand::ToggleSidebar.key_hint()
        ),
        Mode::Details => {
            let mut hint = format!("Esc close · {}", event_action_hint());
            if app.details_event_ref().is_some_and(|event| {
                !event.url.trim().is_empty() || !event.location.trim().is_empty()
            }) {
                hint.push_str(" · o open link/location");
            }
            hint
        }
        Mode::Form => FORM_HINT.into(),
        Mode::Search => {
            "type query · ↑↓ result · Enter activate · Shift-Enter details · Esc close".into()
        }
        Mode::Palette => "type filter · ↑↓ command · Enter run · Esc close".into(),
        Mode::DateJump => "type date · Enter apply · Esc cancel".into(),
        Mode::Help => "j/k scroll · PgUp/PgDn page · Home/End · Esc close".into(),
        Mode::CalendarManager => calendar_manager_help(app),
        Mode::CalendarManagerDetails => "Enter / Esc return to Calendar Manager".into(),
        Mode::CalendarCreate => "Tab field · ←→ source · Ctrl-S save · Esc cancel".into(),
        Mode::CalendarRename => "type title · Ctrl-S save · Esc cancel".into(),
        Mode::CalendarColor => "type #RRGGBB · Ctrl-S save · Esc cancel".into(),
        Mode::CalendarDeleteConfirm => "y delete · n / Esc cancel".into(),
        Mode::InsertLine => "type event · Enter save · Ctrl-E details · Esc cancel".into(),
        Mode::DiscardConfirm => "Y save · N discard · Esc continue editing".into(),
        Mode::Delete => "Y / Enter delete · N / Esc cancel".into(),
        Mode::RecurringEditScope | Mode::RecurringDeleteScope => RECURRING_SCOPE_HINT.into(),
    }
}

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
    let colors = calendar_colors(&app.snapshot.calendars);
    for (index, calendar) in app.snapshot.calendars.iter().enumerate() {
        if last_account != Some(calendar.account.as_str()) {
            if last_account.is_some() {
                lines.push(Line::from(""));
            }
            lines.push(Line::from(Span::styled(
                if calendar.account.is_empty() {
                    "Other"
                } else {
                    &calendar.account
                },
                Style::default()
                    .fg(palette().muted)
                    .add_modifier(Modifier::BOLD),
            )));
            last_account = Some(&calendar.account);
        }
        let selected = focused && index == app.selected_calendar;
        if index == app.selected_calendar {
            selected_line = lines.len();
        }
        let color = colors
            .get(&calendar.id)
            .copied()
            .unwrap_or(palette().accent);
        // The row never wraps, so that one calendar is one row and the scroll can count rows.
        // The marker, the dot, the lock and the checkbox take 8 to 12 columns.
        let lock_width = if calendar.is_writable { 0 } else { 4 };
        let title_width = usize::from(inner.width).saturating_sub(8 + lock_width);
        lines.push(Line::from(vec![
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
                Style::default().fg(if calendar.enabled {
                    palette().success
                } else {
                    palette().muted
                }),
            ),
        ]));
    }
    // Scroll until the selected row is the last visible row. Every line is one row.
    let scroll = u16::try_from(selected_line)
        .unwrap_or(u16::MAX)
        .saturating_sub(inner.height.saturating_sub(1));
    frame.render_widget(Paragraph::new(lines).scroll((scroll, 0)), inner);
}

#[cfg(test)]
mod tests;
