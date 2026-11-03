use super::calendar_manager::calendar_manager_help;
use super::key_hints::{
    DATE_HINT, DAY_WEEK_HINT, FORM_HINT, HELP_KEY, RECURRING_SCOPE_HINT, SELECT_HINT,
    TIMELINE_HINT, event_action_hint, global_hint,
};
use super::text::{date_title, display_width, truncate_display_width};
use super::theme::{calendar_color, palette};
use crate::app::{App, Mode, PaletteCommand, View, VisibleStatus};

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
    // The footer changes length frequently (especially after an error). Clear
    // its one-row buffer first so a shorter hint cannot leave stale glyphs.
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

/// Names the view and its dates once. The Agenda title already names the view.
fn view_context(app: &App) -> String {
    match app.view {
        View::Agenda => date_title(app),
        View::Day | View::Week | View::Month => format!(
            "{} · {}",
            app.view.label().to_ascii_uppercase(),
            date_title(app)
        ),
    }
}

fn footer_hint(app: &App) -> String {
    match app.mode() {
        Mode::Normal => {
            let global = global_hint();
            match app.view {
                View::Day => format!("{SELECT_HINT} · {DATE_HINT} · {TIMELINE_HINT} · {global}"),
                View::Week => format!("{DAY_WEEK_HINT} · {TIMELINE_HINT} · {global}"),
                View::Month => format!("{DAY_WEEK_HINT} · Tab event · {global}"),
                View::Agenda => format!("{SELECT_HINT} · {DATE_HINT} · t today · {global}"),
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
        Mode::QuickAdd => "type expression · Ctrl-S save · Ctrl-E details · Esc cancel".into(),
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
    let mut lines = vec![Line::from(Span::styled(
        "Calendars",
        Style::default()
            .fg(palette().text)
            .add_modifier(Modifier::BOLD),
    ))];
    let mut last_account = None::<&str>;
    let mut selected_line = 0;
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
        let color = calendar_color(Some(&calendar.color));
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
    // Scroll just far enough that the selected row is the last visible row. Every line is one row.
    let scroll = u16::try_from(selected_line)
        .unwrap_or(u16::MAX)
        .saturating_sub(inner.height.saturating_sub(1));
    frame.render_widget(Paragraph::new(lines).scroll((scroll, 0)), inner);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{EventForm, Modal, QueryList};
    use crate::ui::{
        draw,
        test_support::{dense_day_app, rendered},
    };
    use chrono::Utc;
    use ratatui::{Terminal, backend::TestBackend};

    async fn app_with_many_calendars() -> App {
        let mut app = dense_day_app(1, false).await;
        let template = app.snapshot.calendars[0].clone();
        app.snapshot.calendars = (0..30)
            .map(|index| {
                let mut calendar = template.clone();
                calendar.id = format!("many-{index}");
                calendar.title = format!("Zone {index:02}");
                calendar
            })
            .collect();
        app.selected_calendar = 29;
        app
    }

    #[tokio::test]
    async fn the_sidebar_keeps_the_selected_calendar_visible() {
        let mut app = app_with_many_calendars().await;
        app.sidebar_visible = true;
        app.enter_modal(Modal::Calendars);
        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(contents.contains("Zone 29"), "{contents}");
    }

    #[tokio::test]
    async fn the_sidebar_scroll_counts_rows_when_the_titles_are_long() {
        let mut app = app_with_many_calendars().await;
        for calendar in &mut app.snapshot.calendars {
            calendar.title = format!("A very long calendar title {}", calendar.title);
        }
        app.sidebar_visible = true;
        app.enter_modal(Modal::Calendars);
        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(contents.contains("▶ ●"), "{contents}");
    }

    #[tokio::test]
    async fn the_calendar_manager_keeps_the_selected_calendar_visible() {
        let mut app = app_with_many_calendars().await;
        app.enter_modal(Modal::CalendarManager);
        let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        // The details pane also names the calendar. The marker is only in the list.
        assert!(contents.contains("▶ ●"), "{contents}");
    }

    #[tokio::test]
    async fn the_wide_status_line_holds_the_date_title_and_ends_with_the_sync_text() {
        let mut app = dense_day_app(1, false).await;
        app.view = View::Week;
        let line = footer_line(&app, 160).to_string();
        let calendars = app
            .snapshot
            .calendars
            .iter()
            .filter(|calendar| calendar.enabled)
            .count();
        assert!(
            line.starts_with(&format!(
                "  WEEK · {} · {calendars} calendars · ",
                date_title(&app)
            )),
            "{line:?}"
        );
        assert!(line.ends_with(&format!("{} ", sync_text(&app))), "{line:?}");
        assert_eq!(display_width(&line), 160);
    }

    #[tokio::test]
    async fn the_agenda_status_line_names_the_view_only_in_the_date_title() {
        let mut app = dense_day_app(1, false).await;
        app.view = View::Agenda;
        let line = footer_line(&app, 120).to_string();
        assert!(
            line.starts_with(&format!("  {} · ", date_title(&app))),
            "{line:?}"
        );
        assert!(!line.contains("AGENDA"), "{line:?}");
    }

    #[tokio::test]
    async fn a_visible_status_replaces_the_hint_and_the_sync_text() {
        let mut app = dense_day_app(1, false).await;
        app.set_notice("Saved successfully");
        let line = footer_line(&app, 160).to_string();
        assert_eq!(line, " Saved successfully");
        assert!(!line.contains(sync_text(&app)));
    }

    #[tokio::test]
    async fn a_narrow_status_line_truncates_the_hint_before_the_sync_text() {
        let app = dense_day_app(1, false).await;
        let sync = sync_text(&app);
        let line = footer_line(&app, 60).to_string();
        assert!(line.ends_with(&format!(" {sync} ")), "{line:?}");
        assert!(line.contains('…'), "{line:?}");
        assert_eq!(display_width(&line), 60);

        let tiny = footer_line(&app, 10).to_string();
        assert!(!tiny.contains(sync), "{tiny:?}");
        assert!(display_width(&tiny) <= 8, "{tiny:?}");
    }

    #[tokio::test]
    async fn footer_hints_are_contextual_and_fit_narrow_terminals() {
        let mut app = dense_day_app(1, false).await;
        assert!(footer_hint(&app).contains("PgUp/Dn timeline"));
        app.view = View::Month;
        assert!(!footer_hint(&app).contains("timeline"));
        app.view = View::Agenda;
        assert!(footer_hint(&app).contains("j/k select"));
        app.enter_modal(Modal::Calendars);
        assert!(footer_hint(&app).contains("Space visibility"));
        app.enter_modal(Modal::Details { scroll: 0 });
        assert!(footer_hint(&app).contains("D duplicate"));
        let form = EventForm::new(
            0,
            &app.snapshot.calendars,
            app.active_date,
            9 * 60,
            60,
            app.clock,
        );
        app.enter_modal(Modal::Form(Box::new(form)));
        assert!(footer_hint(&app).contains("Ctrl-S save"));
        app.enter_modal(Modal::Search(QueryList::default()));
        assert!(footer_hint(&app).contains("type query"));

        for width in [200, 160, 120, 100, 80] {
            let text = footer_line(&app, width).to_string();
            assert!(display_width(&text) <= usize::from(width));
            let mut terminal = Terminal::new(TestBackend::new(width, 16)).unwrap();
            terminal.draw(|frame| draw(frame, &app)).unwrap();
            assert_eq!(terminal.backend().buffer().area.width, width);
        }

        let mut terminal = Terminal::new(TestBackend::new(120, 16)).unwrap();
        app.set_error("A deliberately long transient footer message");
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(rendered(&terminal).contains("deliberately long"));
        app.clear_status();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(!rendered(&terminal).contains("deliberately long"));
    }

    #[tokio::test]
    async fn footer_prioritizes_errors_then_backend_failures_then_context_hints() {
        let mut app = dense_day_app(1, false).await;
        app.set_notice("Saved successfully");
        app.visible_range_state =
            crate::app::VisibleRangeState::Failed(crate::app::VisibleRangeError {
                request_id: 1,
                range: app.visible_range_request(),
                error: "offline".into(),
                timestamp: Utc::now(),
            });
        let failed = footer_line(&app, 120).to_string();
        assert!(failed.contains("RANGE FAILED"));
        app.set_error("Permission denied");
        let error = footer_line(&app, 120).to_string();
        assert!(error.contains("Permission denied"));
        app.clear_status();
        app.visible_range_state = crate::app::VisibleRangeState::Ready;
        let normal = footer_line(&app, 120).to_string();
        assert!(normal.contains("commands"));
    }
}
