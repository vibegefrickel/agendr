use super::calendar_manager::calendar_manager_help;
use super::key_hints::{
    DATE_HINT, DAY_WEEK_HINT, FORM_HINT, HELP_KEY, RECURRING_SCOPE_HINT, SELECT_HINT,
    TIMELINE_HINT, event_action_hint, global_hint,
};
use super::text::{display_width, truncate_display_width};
use super::theme::{calendar_color, palette};
use crate::app::{App, Mode, PaletteCommand, View, VisibleStatus};
use chrono::Local;
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Padding, Paragraph, Wrap},
};

/// The views in the order of the header tabs.
const TAB_VIEWS: [View; 4] = [View::Day, View::Week, View::Month, View::Agenda];
/// The width of the brand column and of the sync column in the wide header.
const WIDE_HEADER_SIDE_COLUMNS: u16 = 24;
/// The minimum width of the tab column in the wide header.
const WIDE_HEADER_TAB_COLUMNS: u16 = 20;
/// The right padding of the sync text.
const SYNC_RIGHT_PADDING: u16 = 2;

/// The widths of the header columns and the form of the tab labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct HeaderColumns {
    /// The brand column. It is 0 in a narrow header.
    brand: u16,
    /// The tab column.
    tabs: u16,
    /// The sync column, with its right padding.
    sync: u16,
    /// The tabs show only the first letter of each view.
    short_tabs: bool,
}

/// Gives the width of the tab row with full or with short labels.
fn tabs_width(short: bool) -> u16 {
    TAB_VIEWS
        .iter()
        .map(|view| {
            let label = if short {
                1
            } else {
                display_width(view.label())
            };
            u16::try_from(label + 2).unwrap_or(u16::MAX)
        })
        .sum()
}

/// Splits the header. A narrow header drops the brand and shortens the tabs before the sync text.
fn header_columns(width: u16, sync_width: u16) -> HeaderColumns {
    let side = WIDE_HEADER_SIDE_COLUMNS;
    if width >= side * 2 + WIDE_HEADER_TAB_COLUMNS {
        return HeaderColumns {
            brand: side,
            tabs: width - side * 2,
            sync: side,
            short_tabs: false,
        };
    }
    let sync = sync_width.saturating_add(SYNC_RIGHT_PADDING);
    let sync = if sync.saturating_add(tabs_width(true)) <= width {
        sync
    } else {
        0
    };
    let tabs = width - sync;
    HeaderColumns {
        brand: 0,
        tabs,
        sync,
        short_tabs: tabs < tabs_width(false),
    }
}

/// Gives the sync state text of the header.
fn sync_text(app: &App) -> &'static str {
    if app.backend.syncing {
        "↻ Syncing…"
    } else if let Some(updated) = app.snapshot.updated_at {
        let age = app
            .clock
            .now()
            .signed_duration_since(updated.with_timezone(&Local));
        if age.num_minutes() < 1 {
            "✓ Updated now"
        } else {
            "✓ Cached"
        }
    } else {
        "○ Offline cache"
    }
}

pub(super) fn draw_header(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let sync = sync_text(app);
    let split = header_columns(
        area.width,
        u16::try_from(display_width(sync)).unwrap_or(u16::MAX),
    );
    let columns = Layout::horizontal([
        Constraint::Length(split.brand),
        Constraint::Length(split.tabs),
        Constraint::Length(split.sync),
    ])
    .split(area);
    let brand = Line::from(vec![
        Span::styled("  ◉ ", Style::default().fg(palette().error)),
        Span::styled(
            "Carl",
            Style::default()
                .fg(palette().text)
                .add_modifier(Modifier::BOLD),
        ),
    ]);
    frame.render_widget(
        Paragraph::new(brand)
            .style(Style::default().bg(palette().panel))
            .block(Block::default().padding(Padding::top(1))),
        columns[0],
    );

    let tabs = TAB_VIEWS
        .into_iter()
        .map(|view| {
            let label = if split.short_tabs {
                view.label().chars().take(1).collect::<String>()
            } else {
                view.label().to_owned()
            };
            let style = if view == app.view {
                Style::default()
                    .fg(palette().bg)
                    .bg(palette().accent)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(palette().muted)
            };
            Span::styled(format!(" {label} "), style)
        })
        .collect::<Vec<_>>();
    frame.render_widget(
        Paragraph::new(Line::from(tabs))
            .alignment(Alignment::Center)
            .style(Style::default().bg(palette().panel))
            .block(Block::default().padding(Padding::top(1))),
        columns[1],
    );

    frame.render_widget(
        Paragraph::new(sync)
            .alignment(Alignment::Right)
            .style(Style::default().fg(palette().muted).bg(palette().panel))
            .block(Block::default().padding(Padding {
                left: 0,
                right: SYNC_RIGHT_PADDING,
                top: 1,
                bottom: 0,
            })),
        columns[2],
    );
}

pub(super) fn draw_footer(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let (text, status_style) = footer_text(app, area.width);
    // The footer changes length frequently (especially after an error). Clear
    // its one-row buffer first so a shorter hint cannot leave stale glyphs.
    frame.render_widget(Clear, area);
    let line = Line::from(Span::styled(text, status_style));
    frame.render_widget(
        Paragraph::new(line)
            .style(Style::default().bg(palette().panel))
            .block(
                Block::default()
                    .borders(Borders::TOP)
                    .border_style(Style::default().fg(palette().border_muted)),
            ),
        area,
    );
}

fn footer_text(app: &App, width: u16) -> (String, Style) {
    let width = usize::from(width.saturating_sub(2));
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
        return (
            format!(" {}", truncate_display_width(text, width.saturating_sub(1))),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        );
    }
    let hint = footer_hint(app);
    let prefix = if width >= 120 {
        format!(
            " {} · {} · {} calendars · ",
            app.view.label().to_ascii_uppercase(),
            app.active_date.format("%a %-d %b %Y"),
            app.snapshot
                .calendars
                .iter()
                .filter(|calendar| calendar.enabled)
                .count(),
        )
    } else if width >= 96 {
        format!(
            " {} · {} · ",
            app.view.label().to_ascii_uppercase(),
            app.active_date.format("%-d %b")
        )
    } else {
        String::new()
    };
    let available = width.saturating_sub(display_width(&prefix));
    (
        format!(
            " {prefix}{}",
            truncate_display_width(&hint, available.saturating_sub(1))
        ),
        Style::default().fg(palette().muted),
    )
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
        .title(" Calendars ")
        .borders(Borders::RIGHT | Borders::TOP | Borders::BOTTOM)
        .border_style(Style::default().fg(if focused {
            palette().accent
        } else {
            palette().border
        }))
        .style(Style::default().bg(palette().panel));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let mut lines = Vec::new();
    let mut last_account = None::<&str>;
    for (index, calendar) in app.snapshot.calendars.iter().enumerate() {
        if last_account != Some(calendar.account.as_str()) {
            if !lines.is_empty() {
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
        let color = calendar_color(Some(&calendar.color));
        lines.push(Line::from(vec![
            Span::styled(
                if selected { "▶ " } else { "  " },
                Style::default().fg(palette().accent),
            ),
            Span::styled("● ", Style::default().fg(color)),
            Span::styled(
                calendar.title.clone(),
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
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: true })
            .style(Style::default().bg(palette().panel)),
        inner,
    );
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

    #[test]
    fn a_narrow_header_drops_the_brand_then_shortens_the_tabs() {
        let wide = |tabs| HeaderColumns {
            brand: 24,
            tabs,
            sync: 24,
            short_tabs: false,
        };
        assert_eq!(header_columns(120, 8), wide(72));
        assert_eq!(header_columns(68, 8), wide(20));
        assert_eq!(
            header_columns(40, 8),
            HeaderColumns {
                brand: 0,
                tabs: 30,
                sync: 10,
                short_tabs: false
            }
        );
        assert_eq!(
            header_columns(40, 15),
            HeaderColumns {
                brand: 0,
                tabs: 23,
                sync: 17,
                short_tabs: true
            }
        );
        assert_eq!(
            header_columns(20, 15),
            HeaderColumns {
                brand: 0,
                tabs: 20,
                sync: 0,
                short_tabs: true
            }
        );
        assert_eq!((tabs_width(false), tabs_width(true)), (26, 12));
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
        let form = EventForm::new(0, &app.snapshot.calendars, app.active_date, 9 * 60, 60);
        app.enter_modal(Modal::Form(Box::new(form)));
        assert!(footer_hint(&app).contains("Ctrl-S save"));
        app.enter_modal(Modal::Search(QueryList::default()));
        assert!(footer_hint(&app).contains("type query"));

        for width in [200, 160, 120, 100, 80] {
            let (text, _) = footer_text(&app, width);
            assert!(display_width(&text) <= usize::from(width.saturating_sub(1)));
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
        let (failed, _) = footer_text(&app, 120);
        assert!(failed.contains("RANGE FAILED"));
        app.set_error("Permission denied");
        let (error, _) = footer_text(&app, 120);
        assert!(error.contains("Permission denied"));
        app.clear_status();
        app.visible_range_state = crate::app::VisibleRangeState::Ready;
        let (normal, _) = footer_text(&app, 120);
        assert!(normal.contains("commands"));
    }
}
