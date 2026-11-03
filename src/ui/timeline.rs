use super::modals::draw_drag_preview;
use super::text::{
    TOO_SMALL_HINT, content_block, display_width, draw_empty, hour_text, time_text,
    truncate_display_width,
};
use super::theme::{
    accent_style, calendar_color, event_style, long_event_style, palette, selection_border_style,
    selection_style,
};
use crate::{
    app::{App, DragPreview},
    layout::{
        LongEventPaint, LongEventVisualRun, TimelineLayout, long_event_paints,
        long_event_visual_runs, timed_items, timeline_segments,
    },
    model::Event,
};
use chrono::{Datelike, Timelike};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};

/// Draws the Day or the Week view; `TimelineLayout` picks the days from the active view.
pub(super) fn draw_timeline_view(frame: &mut Frame<'_>, app: &App, area: Rect) {
    draw_timeline(frame, app, area);
    draw_drag_preview(frame, app, area);
}

/// Paints the view block, then the grid from the layout that the hit testing also uses.
fn draw_timeline(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let block = content_block();
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let events = app.visible_events();
    let Some(layout) = TimelineLayout::new(app, area, &events).filter(TimelineLayout::fits_width)
    else {
        draw_empty(
            frame,
            inner,
            "The time grid needs more space",
            TOO_SMALL_HINT,
        );
        return;
    };
    draw_timeline_day_headers(frame, app, &layout);
    if layout.all_day_rows > 0 {
        draw_timeline_all_day(frame, app, &events, &layout);
    }
    draw_timeline_grid_rows(frame, app, &layout);
    draw_timeline_events(frame, app, &events, &layout);
    draw_drag_ghost(frame, app, &layout);
}

/// Paints the proposed slot of a timed drag over the grid, so that the target is visible.
fn draw_drag_ghost(frame: &mut Frame<'_>, app: &App, layout: &TimelineLayout) {
    let Some(DragPreview::Timed {
        title,
        proposed_start,
        proposed_end,
        ..
    }) = app.drag_preview()
    else {
        return;
    };
    let style = accent_style();
    for rect in layout.range_rects(proposed_start, proposed_end) {
        frame.render_widget(Clear, rect);
        frame.render_widget(Block::default().style(style), rect);
        let label = truncate_display_width(&format!("▷ {title}"), usize::from(rect.width));
        frame.render_widget(
            Paragraph::new(label).style(style),
            Rect::new(rect.x, rect.y, rect.width, 1),
        );
    }
}

/// Tells whether the labels must fit the narrow columns of a seven-day week.
fn compact_week_labels(layout: &TimelineLayout) -> bool {
    layout.days.len() == 7
}

/// Gives the ISO week for the corner. A Day view names the week of its own day. A Week view is a
/// rolling window of seven days. It names the week of its fourth day, which holds most of them.
fn timeline_iso_week(layout: &TimelineLayout) -> Option<u32> {
    let index = if layout.days.len() == 1 { 0 } else { 3 };
    layout.days.get(index).map(|day| day.iso_week().week())
}

/// Paints the headers before the grid rows, so the today band stays under the grid lines.
/// The corner above the time labels shows the ISO week of the view.
fn draw_timeline_day_headers(frame: &mut Frame<'_>, app: &App, layout: &TimelineLayout) {
    if let Some(week) = timeline_iso_week(layout) {
        let label_column = layout.label_column();
        frame.render_widget(
            Paragraph::new(format!("W{week:02}")).style(Style::default().fg(palette().muted)),
            Rect::new(label_column.x, layout.inner.y, label_column.width, 1),
        );
    }
    for (index, day) in layout.days.iter().enumerate() {
        let is_today = *day == app.clock.today();
        let is_selected = *day == app.active_date;
        frame.render_widget(
            Paragraph::new(format!("{} {}", day.format("%a"), day.day()))
                .alignment(Alignment::Center)
                .style(if is_today {
                    accent_style()
                } else if is_selected {
                    selection_style().add_modifier(Modifier::BOLD)
                } else {
                    Style::default()
                        .fg(palette().text)
                        .add_modifier(Modifier::BOLD)
                }),
            layout.day_header(index),
        );
    }
}

/// Keeps the all-day lanes apart from the timed grid, because they use their own row budget.
fn draw_timeline_all_day(
    frame: &mut Frame<'_>,
    app: &App,
    events: &[&Event],
    layout: &TimelineLayout,
) {
    let compact_week_labels = compact_week_labels(layout);
    let label_column = layout.label_column();
    frame.render_widget(
        Paragraph::new("all-day").style(Style::default().fg(palette().muted)),
        Rect::new(label_column.x, layout.all_day_y(), label_column.width, 1),
    );
    for lane in 0..layout.all_day_lanes {
        for day_index in 0..layout.days.len() {
            if let Some(event_index) = layout.all_day_event(day_index, lane) {
                let event = events[event_index];
                let selected = event_index == app.selected_event;
                let color =
                    calendar_color(app.calendar(&event.calendar_id).map(|c| c.color.as_str()));
                let rect = layout.all_day_lane(day_index, lane);
                let label = if selected {
                    format!("▶ {}", event.display_title())
                } else {
                    format!(" {}", event.display_title())
                };
                frame.render_widget(
                    Paragraph::new(if compact_week_labels {
                        fit_timeline_label(&label, rect.width)
                    } else {
                        label
                    })
                    .style(event_style(color, selected)),
                    rect,
                );
            }
        }
    }
    if layout.all_day_overflow > 0 {
        for day_index in 0..layout.days.len() {
            let hidden = layout.hidden_all_day_events(day_index);
            if hidden > 0 {
                frame.render_widget(
                    Paragraph::new(format!(" +{hidden} more"))
                        .style(Style::default().fg(palette().muted)),
                    layout.all_day_overflow_row(day_index),
                );
            }
        }
    }
}

/// Paints the hour labels and grid lines before the events, so events cover them.
fn draw_timeline_grid_rows(frame: &mut Frame<'_>, app: &App, layout: &TimelineLayout) {
    let viewport = layout.viewport;
    let label_column = layout.label_column();
    for row in 0..viewport.rows {
        let minute = viewport
            .start_minute
            .saturating_add(row.saturating_mul(viewport.minutes_per_row));
        let y = layout.grid_y + row;
        let major = minute % 60 == 0;
        if major {
            frame.render_widget(
                Paragraph::new(hour_text(app, u32::from(minute / 60)))
                    .style(Style::default().fg(palette().muted)),
                Rect::new(label_column.x, y, label_column.width, 1),
            );
        }
        for column in layout.day_columns() {
            frame.render_widget(
                Paragraph::new(if major { "─" } else { "┄" })
                    .style(Style::default().fg(palette().grid)),
                Rect::new(column.x, y, column.width, 1),
            );
        }
    }
}

/// Paints the timed events per day, because each day column has its own segment layout.
fn draw_timeline_events(
    frame: &mut Frame<'_>,
    app: &App,
    events: &[&Event],
    layout: &TimelineLayout,
) {
    let viewport = layout.viewport;
    let compact_week_labels = compact_week_labels(layout);
    let now = app.clock.zoned_now();
    let mut labeled_long_events = std::collections::HashSet::new();
    for (day_index, day) in layout.days.iter().enumerate() {
        let cell = layout.day_cell(day_index);
        if *day == now.date_naive() {
            let minute = u16::try_from(now.hour() * 60 + now.minute()).unwrap_or(u16::MAX);
            if let Some(row) = viewport.row_for(minute) {
                frame.render_widget(
                    Paragraph::new("━━━━ now").style(
                        Style::default()
                            .fg(palette().error)
                            .add_modifier(Modifier::BOLD),
                    ),
                    Rect::new(cell.x, cell.y + row, cell.width, 1),
                );
            }
        }
        let items = timed_items(app.clock.zone(), events, *day);
        let segments = timeline_segments(events, &items, cell, viewport);
        let paints = long_event_paints(
            &long_event_visual_runs(&segments),
            layout.days.len() == 1,
            cell,
            &mut labeled_long_events,
        );
        draw_long_event_runs(frame, app, events, &paints);
        let mut labeled_foreground_events = std::collections::HashSet::new();
        for positioned in segments.into_iter().filter(|segment| !segment.is_long) {
            debug_assert!(positioned.end_minute > positioned.start_minute);
            let rect = positioned.rect;
            let event = events[positioned.event_index];
            let selected = positioned.event_index == app.selected_event;
            let color = calendar_color(app.calendar(&event.calendar_id).map(|c| c.color.as_str()));
            let show_label = labeled_foreground_events.insert(positioned.event_index);
            let selection_prefix = if selected { "▶ " } else { "" };
            let label = if !show_label {
                String::new()
            } else if rect.height >= 3 {
                format!(
                    "{selection_prefix}{}\n{}–{}",
                    event.display_title(),
                    time_text(app, &event.start.with_timezone(&app.clock.zone())),
                    time_text(app, &event.end.with_timezone(&app.clock.zone()))
                )
            } else if rect.height == 2 {
                format!("{selection_prefix}{}", event.display_title())
            } else {
                // A one-row event still needs an identifying label. The
                // terminal clips this naturally in narrow Day/Week columns;
                // replacing it with a bare bullet made short timed events
                // look as though the overlap layout had dropped them.
                format!(
                    "{}{}",
                    if selected { "▶ " } else { "• " },
                    event.display_title()
                )
            };
            let label = if compact_week_labels {
                compact_week_timeline_label(&label, rect.width, rect.height, false)
            } else {
                label
            };
            // Paragraph only writes its glyphs. Paint the whole event region
            // first so a shorter later label cannot leave a suffix from an
            // earlier event in the same terminal cells.
            let style = event_style(color, selected);
            frame.render_widget(Block::default().style(style), rect);
            let widget = Paragraph::new(label)
                .wrap(Wrap { trim: true })
                .style(style)
                .block(
                    Block::default()
                        // A two-row terminal block has no usable inner line
                        // once top and bottom borders are applied. Keep its
                        // title visible; three rows can afford the frame.
                        .borders(if rect.height >= 3 && rect.width >= 5 {
                            Borders::ALL
                        } else {
                            Borders::empty()
                        })
                        .border_style(selection_border_style(color, selected)),
                );
            frame.render_widget(widget, rect);
        }
    }
}

fn draw_long_event_runs(
    frame: &mut Frame<'_>,
    app: &App,
    events: &[&Event],
    paints: &[LongEventPaint],
) {
    for paint in paints {
        let run = &paint.run;
        let event = events[run.event_index];
        let selected = run.event_index == app.selected_event;
        let style = long_event_style(selected);
        if let Some(rail) = paint.rail {
            frame.render_widget(
                Paragraph::new(long_day_rail_text(run))
                    .style(style)
                    .wrap(Wrap { trim: true }),
                rail,
            );
        }
        let Some(label_area) = paint.label else {
            continue;
        };
        let times = format!(
            "{}–{}",
            time_text(app, &event.start.with_timezone(&app.clock.zone())),
            time_text(app, &event.end.with_timezone(&app.clock.zone()))
        );
        let marker = if selected { "▶ " } else { "" };
        if paint.rail.is_some() {
            frame.render_widget(
                Paragraph::new(format!(" {marker}{}  {times}", event.display_title()))
                    .wrap(Wrap { trim: true })
                    .style(style),
                label_area,
            );
        } else {
            let continuation = if run.clipped_top { "↑ " } else { "" };
            let label = format!("{marker}{continuation}{}  {times}", event.display_title());
            frame.render_widget(
                Paragraph::new(fit_timeline_label(&label, label_area.width))
                    .wrap(Wrap { trim: true })
                    .style(style),
                label_area,
            );
        }
    }
}

fn long_day_rail_text(run: &LongEventVisualRun) -> String {
    let mut text = String::new();
    for row in 0..run.rect.height {
        let glyph = if row == 0 {
            if run.clipped_top { "↑" } else { "┌" }
        } else if row + 1 == run.rect.height {
            if run.clipped_bottom { "↓" } else { "└" }
        } else {
            "│"
        };
        if row > 0 {
            text.push('\n');
        }
        text.push_str(glyph);
    }
    text
}

/// Week columns can be only a handful of terminal cells wide.  Clip labels
/// before Ratatui paints them so truncation is deterministic, Unicode-width
/// aware, and never depends on a neighbouring day column being empty.
fn fit_timeline_label(label: &str, width: u16) -> String {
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

fn compact_week_timeline_label(label: &str, width: u16, height: u16, long: bool) -> String {
    if long || height < 3 {
        return fit_timeline_label(label, width);
    }
    let mut lines = label.lines();
    let title = fit_timeline_label(lines.next().unwrap_or_default(), width);
    let detail = lines.next().unwrap_or_default();
    // A time range is less useful than a stable title in a tiny Week cell.
    if width < 7 || detail.is_empty() {
        title
    } else {
        format!(
            "{title}\n{}",
            truncate_display_width(detail, usize::from(width))
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{ClockZone, View},
        backend::CalendarBackend,
        config::Config,
        hit_test::{CalendarHitGeometry, CalendarHitTarget},
        layout::item_for_day_in,
        model::{AuthorizationStatus, Snapshot},
        ui::{
            calendar_hit_geometry, draw,
            test_support::{august_27_mixed_event_app, dense_day_app, fixture_local_utc, rendered},
        },
    };
    use chrono::{Duration, NaiveDate, Utc};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::{Terminal, backend::TestBackend};

    #[tokio::test]
    async fn timeline_reports_all_day_overflow_instead_of_hiding_lanes() {
        let mut app = dense_day_app(8, true).await;
        app.view = View::Day;
        assert_eq!(app.visible_events().len(), 8);

        let mut terminal = Terminal::new(TestBackend::new(120, 11)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(rendered(&terminal).contains("more"));
    }

    #[tokio::test]
    async fn timeline_paints_short_events_after_a_multiday_timed_background() {
        let mut app = dense_day_app(7, false).await;
        let day = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
        let schedule = [
            ("2026-08-16 00:00", "2026-08-31 23:59"),
            ("2026-08-27 08:00", "2026-08-27 09:00"),
            ("2026-08-27 08:30", "2026-08-27 10:00"),
            ("2026-08-27 10:00", "2026-08-27 11:00"),
            ("2026-08-27 12:30", "2026-08-27 14:00"),
            ("2026-08-27 13:00", "2026-08-27 15:00"),
            ("2026-08-27 15:00", "2026-08-27 16:00"),
        ];
        for (event, (start, end)) in app.snapshot.events.iter_mut().zip(schedule) {
            event.start = fixture_local_utc(start);
            event.end = fixture_local_utc(end);
        }
        app.snapshot.events[0].id = "multiday-background".into();
        app.active_date = day;
        app.view = View::Day;

        let Some(CalendarHitGeometry::Day(geometry)) =
            calendar_hit_geometry(&app, Rect::new(0, 0, 120, 60))
        else {
            panic!("day geometry must be available");
        };
        let timed_regions = geometry
            .event_regions
            .iter()
            .filter(|region| {
                region.event_id == "multiday-background" || region.event_id.starts_with("dense-")
            })
            .collect::<Vec<_>>();

        assert_eq!(
            timed_regions
                .iter()
                .map(|region| region.event_id.as_str())
                .collect::<std::collections::HashSet<_>>()
                .len(),
            7
        );
        assert!(
            timed_regions
                .iter()
                .any(|region| region.event_id == "multiday-background")
        );
        assert!(timed_regions.iter().all(|region| {
            region.rect.width > 0
                && region.rect.height > 0
                && region.rect.x >= geometry.timed_area.x
                && region.rect.x.saturating_add(region.rect.width)
                    <= geometry
                        .timed_area
                        .x
                        .saturating_add(geometry.timed_area.width)
                && region.rect.y >= geometry.timed_area.y
                && region.rect.y.saturating_add(region.rect.height)
                    <= geometry
                        .timed_area
                        .y
                        .saturating_add(geometry.timed_area.height)
        }));
    }

    #[tokio::test]
    async fn one_row_timeline_events_keep_an_identifying_label() {
        let mut app = dense_day_app(2, false).await;
        let day = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
        app.snapshot.events[0].start = fixture_local_utc("2026-08-16 00:00");
        app.snapshot.events[0].end = fixture_local_utc("2026-08-31 23:59");
        app.snapshot.events[1].start = fixture_local_utc("2026-08-27 09:45");
        app.snapshot.events[1].end = fixture_local_utc("2026-08-27 10:00");
        app.active_date = day;
        app.view = View::Day;

        let mut terminal = Terminal::new(TestBackend::new(120, 60)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(
            rendered(&terminal).contains("• Dense event 1"),
            "{}",
            rendered(&terminal)
        );
    }

    async fn two_long_events_app() -> App {
        let mut app = dense_day_app(2, false).await;
        for (index, event) in app.snapshot.events.iter_mut().enumerate() {
            event.title = format!("Marathon {index}");
            event.start = fixture_local_utc("2026-08-27 08:00");
            event.end = fixture_local_utc("2026-08-27 16:00");
        }
        app.active_date = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
        app.view = View::Day;
        app
    }

    #[tokio::test]
    async fn long_events_with_the_same_start_keep_their_own_labels() {
        let app = two_long_events_app().await;
        let mut terminal = Terminal::new(TestBackend::new(120, 60)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(contents.contains("Marathon 0"), "{contents}");
        assert!(contents.contains("Marathon 1"), "{contents}");
    }

    #[tokio::test]
    async fn a_long_event_answers_only_where_the_renderer_paints_it() {
        let app = two_long_events_app().await;
        let Some(CalendarHitGeometry::Day(geometry)) =
            calendar_hit_geometry(&app, Rect::new(0, 0, 120, 60))
        else {
            panic!("day geometry must be available");
        };
        let regions = &geometry.event_regions;
        // The two labels use the first two rows. The row below has a rail only. The right half of the cell is empty.
        let column = geometry.day_columns[0].rect;
        let x = column.x + column.width - 1;
        let y = regions.iter().map(|region| region.rect.y).min().unwrap() + 2;
        assert!(matches!(
            geometry.hit_test(x, y),
            CalendarHitTarget::TimedSlot { .. }
        ));
    }

    #[tokio::test]
    async fn the_timeline_corner_shows_the_iso_week_of_the_first_day() {
        let mut app = august_27_mixed_event_app().await;
        // August 27, 2026 is a Thursday in ISO week 35.
        app.view = View::Day;
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(contents.contains("W35"), "{contents}");

        app.view = View::Week;
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(contents.contains("W35"), "{contents}");
    }

    #[tokio::test]
    async fn a_rolling_week_shows_the_iso_week_of_its_fourth_day() {
        let mut app = august_27_mixed_event_app().await;
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        // Both windows hold mostly days of ISO week 45, which starts on Monday, November 2, 2026.
        for (week_start, first_day) in [("monday", (2026, 10, 31)), ("sunday", (2026, 11, 1))] {
            app.config.week_start = week_start.into();
            app.view = View::Week;
            app.active_date =
                NaiveDate::from_ymd_opt(first_day.0, first_day.1, first_day.2).unwrap();
            terminal.draw(|frame| draw(frame, &app)).unwrap();
            assert!(rendered(&terminal).contains("W45"), "{week_start}");
        }
        app.view = View::Day;
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(rendered(&terminal).contains("W44"));
    }

    #[tokio::test]
    async fn day_timeline_writes_short_event_labels_into_the_final_buffer() {
        let mut app = august_27_mixed_event_app().await;
        app.view = View::Day;
        assert_eq!(app.visible_events().len(), 8);

        let mut terminal = Terminal::new(TestBackend::new(160, 60)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        for title in ["QNAP", "Dev Stand-up", "Service Review"] {
            assert!(
                contents.contains(title),
                "short event label {title:?} was erased from the final buffer: {contents:?}"
            );
        }
    }

    #[tokio::test]
    async fn selected_timeline_events_keep_calendar_color_and_use_the_hit_test_identity() {
        let mut app = august_27_mixed_event_app().await;
        app.view = View::Day;
        crate::ui::test_support::pin_half_hour_rows(&mut app);
        let area = Rect::new(0, 0, 160, 60);
        let Some(CalendarHitGeometry::Day(geometry)) = calendar_hit_geometry(&app, area) else {
            panic!("day geometry must be available");
        };
        let qnap = app
            .visible_events()
            .iter()
            .find(|event| event.title == "QNAP Festplatte Dima Disk 1")
            .map(|event| (event.id.clone(), event.calendar_id.clone()))
            .unwrap();
        let qnap_region = geometry
            .event_regions
            .iter()
            .find(|region| region.event_id == qnap.0)
            .unwrap();
        let CalendarHitTarget::ExistingEvent { event_id } =
            geometry.hit_test(qnap_region.rect.x, qnap_region.rect.y)
        else {
            panic!("QNAP region must hit QNAP");
        };
        app.selected_event = app
            .visible_events()
            .iter()
            .position(|event| event.id == event_id)
            .unwrap();
        let qnap_color = calendar_color(app.calendar(&qnap.1).map(|c| c.color.as_str()));

        let mut terminal = Terminal::new(TestBackend::new(160, 60)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(
            contents.contains("▶ QNAP Festplatte Dima Disk 1"),
            "{contents:?}"
        );
        assert!(contents.contains("• Dev Stand-up"), "{contents:?}");
        let cell = &terminal.backend().buffer()[(qnap_region.rect.x, qnap_region.rect.y)];
        assert_eq!(cell.symbol(), "▶");
        assert_eq!(cell.bg, qnap_color, "selection must retain calendar color");

        for (title, marker) in [
            ("Veronica - Music", "▶ Veronica - Music"),
            ("Maxim Granitskiy-Vacation", "▶ Maxim Granitskiy-Vacation"),
            ("Sommerferien", "▶ Sommerferien"),
        ] {
            let event_id = app
                .visible_events()
                .iter()
                .find(|event| event.title == title)
                .map(|event| event.id.clone())
                .unwrap();
            app.selected_event = app
                .visible_events()
                .iter()
                .position(|candidate| candidate.id == event_id)
                .unwrap();
            terminal.draw(|frame| draw(frame, &app)).unwrap();
            assert!(
                rendered(&terminal).contains(marker),
                "selected {title:?} needs an explicit marker"
            );
        }
    }

    #[test]
    fn week_label_compaction_preserves_selection_and_unicode_display_width() {
        assert_eq!(fit_timeline_label("▶ Service Review", 1), "▶");
        assert_eq!(fit_timeline_label("▶ Service Review", 2), "▶");
        assert_eq!(fit_timeline_label("▶ Service Review", 3), "▶ …");
        assert_eq!(
            fit_timeline_label("▶ Überprüfung der Service Review", 12),
            "▶ Überprüfu…"
        );
        assert_eq!(
            compact_week_timeline_label("▶ Service Review\n15:45–16:00", 6, 3, false),
            "▶ Ser…"
        );
    }

    #[tokio::test]
    async fn week_view_compacts_labels_without_crossing_day_columns_or_losing_hits() {
        let mut app = august_27_mixed_event_app().await;
        app.view = View::Week;
        // The labels of this test expect the 07:00 start of the old automatic viewport.
        app.timeline_start_minute = 7 * 60;
        let selected_id = app
            .visible_events()
            .iter()
            .find(|event| event.title == "QNAP Festplatte Dima Disk 1")
            .map(|event| event.id.clone())
            .unwrap();
        app.selected_event = app
            .visible_events()
            .iter()
            .position(|event| event.id == selected_id)
            .unwrap();
        let selected_color = app
            .visible_events()
            .iter()
            .find(|event| event.id == selected_id)
            .map(|event| calendar_color(app.calendar(&event.calendar_id).map(|c| c.color.as_str())))
            .unwrap();

        for width in [200, 160, 120, 100, 80] {
            let area = Rect::new(0, 0, width, 40);
            let Some(CalendarHitGeometry::Week(geometry)) = calendar_hit_geometry(&app, area)
            else {
                panic!("week geometry must fit at width {width}");
            };
            for region in &geometry.event_regions {
                let column = geometry
                    .day_columns
                    .iter()
                    .find(|column| {
                        region.rect.x >= column.rect.x
                            && region.rect.x.saturating_add(region.rect.width)
                                <= column.rect.x.saturating_add(column.rect.width)
                    })
                    .unwrap_or_else(|| {
                        panic!("{} escaped a day column at width {width}", region.event_id)
                    });
                assert!(column.rect.contains(region.rect.x, region.rect.y));
            }
            let qnap_region = geometry
                .event_regions
                .iter()
                .find(|region| region.event_id == selected_id)
                .unwrap();
            assert!(matches!(
                &geometry.hit_test(qnap_region.rect.x, qnap_region.rect.y),
                CalendarHitTarget::ExistingEvent { event_id } if event_id == &selected_id
            ));

            let mut terminal = Terminal::new(TestBackend::new(width, 40)).unwrap();
            terminal.draw(|frame| draw(frame, &app)).unwrap();
            let contents = rendered(&terminal);
            assert!(
                contents.contains('▶'),
                "selected marker missing at width {width}: {contents:?}"
            );
            let selected_cell =
                &terminal.backend().buffer()[(qnap_region.rect.x, qnap_region.rect.y)];
            assert_eq!(selected_cell.symbol(), "▶");
            assert_eq!(selected_cell.bg, selected_color);
            assert!(
                !contents.contains("│1") && !contents.contains("│2"),
                "Week must not expose internal long-event lane numbers: {contents:?}"
            );
            assert!(
                !contents.contains("..."),
                "Week must not emit long-event continuation artifacts: {contents:?}"
            );
            assert!(
                !contents.contains("Dev Stand-uptte Dima Disk 1"),
                "stale label suffix at width {width}: {contents:?}"
            );
            assert!(
                contents.contains("Maxim"),
                "Week needs a discoverable long-event annotation at width {width}: {contents:?}"
            );

            let maxim_id = app
                .visible_events()
                .iter()
                .find(|event| event.title == "Maxim Granitskiy-Vacation")
                .map(|event| event.id.as_str())
                .unwrap();
            let maxim_rows = geometry
                .event_regions
                .iter()
                .filter(|region| region.event_id == maxim_id)
                .collect::<Vec<_>>();
            let top_row = maxim_rows.iter().map(|region| region.rect.y).min().unwrap();
            for region in maxim_rows
                .into_iter()
                .filter(|region| region.rect.y > top_row)
            {
                let symbol = terminal.backend().buffer()[(region.rect.x, region.rect.y)].symbol();
                assert!(
                    !matches!(symbol, "│" | "┌" | "└" | "↓"),
                    "Week long events must not paint vertical rails: {contents:?}"
                );
            }
        }
    }

    #[test]
    fn day_long_event_rail_is_a_single_continuous_presentation_run() {
        let run = LongEventVisualRun {
            event_index: 0,
            rect: Rect::new(0, 0, 1, 4),
            clipped_top: true,
            clipped_bottom: true,
        };
        assert_eq!(long_day_rail_text(&run), "↑\n│\n│\n↓");

        let bounded = LongEventVisualRun {
            clipped_top: false,
            clipped_bottom: false,
            ..run
        };
        assert_eq!(long_day_rail_text(&bounded), "┌\n│\n│\n└");
    }

    #[tokio::test]
    async fn august_27_timeline_keeps_short_foreground_events_readable_and_hittable() {
        let mut app = august_27_mixed_event_app().await;
        app.view = View::Day;
        crate::ui::test_support::pin_half_hour_rows(&mut app);
        let area = Rect::new(0, 0, 160, 60);
        let Some(CalendarHitGeometry::Day(geometry)) = calendar_hit_geometry(&app, area) else {
            panic!("day geometry must be available");
        };

        let timed = geometry
            .event_regions
            .iter()
            .filter(|region| region.event_id != "sommerferien")
            .collect::<Vec<_>>();
        assert_eq!(
            timed
                .iter()
                .map(|region| region.event_id.as_str())
                .collect::<std::collections::HashSet<_>>()
                .len(),
            7
        );
        assert!(timed.iter().all(|region| {
            region.rect.width > 0
                && region.rect.height > 0
                && region.rect.x >= geometry.timed_area.x
                && region.rect.x.saturating_add(region.rect.width)
                    <= geometry
                        .timed_area
                        .x
                        .saturating_add(geometry.timed_area.width)
                && region.rect.y >= geometry.timed_area.y
                && region.rect.y.saturating_add(region.rect.height)
                    <= geometry
                        .timed_area
                        .y
                        .saturating_add(geometry.timed_area.height)
        }));

        let region = |title: &str| {
            let event = app
                .snapshot
                .events
                .iter()
                .find(|event| event.title == title)
                .unwrap();
            timed
                .iter()
                .find(|region| region.event_id == event.id)
                .unwrap()
        };
        let qnap = region("QNAP Festplatte Dima Disk 1");
        let standup = region("Dev Stand-up");
        let jira = region("Service Review: Tickets in Jira (Cloudvoid and Bestex)");
        let cloudvoid = region("Service Review: Cloudvoid (ConnectWise tickets)");
        assert_ne!(qnap.rect, standup.rect);
        assert_ne!(jira.rect, cloudvoid.rect);

        let events = app.visible_events();
        let items = events
            .iter()
            .enumerate()
            .filter(|(_, event)| !event.all_day)
            .filter_map(|(event_index, event)| {
                item_for_day_in(
                    &ClockZone::Machine,
                    event_index,
                    event.start,
                    event.end,
                    false,
                    app.active_date,
                )
            })
            .collect::<Vec<_>>();
        let cell = Rect::new(
            geometry.timed_area.x,
            geometry.timed_area.y,
            geometry.timed_area.width,
            geometry.timed_area.height,
        );
        let segments = timeline_segments(&events, &items, cell, geometry.viewport);
        let maxim_index = events
            .iter()
            .position(|event| event.title == "Maxim Granitskiy-Vacation")
            .unwrap();
        let sven_index = events
            .iter()
            .position(|event| event.title == "Sven Olde Daalhuis-Homeoffice")
            .unwrap();
        let qnap_index = events
            .iter()
            .position(|event| event.title == "QNAP Festplatte Dima Disk 1")
            .unwrap();
        let maxim_during_three_way = segments
            .iter()
            .find(|segment| {
                segment.event_index == maxim_index
                    && segment.start_minute == 9 * 60
                    && segment.end_minute == 9 * 60 + 30
            })
            .unwrap();
        let maxim_after_sven = segments
            .iter()
            .find(|segment| segment.event_index == maxim_index && segment.start_minute == 17 * 60)
            .unwrap();
        let qnap_segment = segments
            .iter()
            .find(|segment| segment.event_index == qnap_index)
            .unwrap();
        assert!(maxim_after_sven.rect.width > maxim_during_three_way.rect.width);
        assert!(qnap_segment.rect.width > cell.width / 2);
        assert!(
            segments
                .iter()
                .filter(|segment| segment.event_index == sven_index)
                .all(|segment| segment.start_minute >= 8 * 60 && segment.end_minute <= 17 * 60)
        );
        // A long segment is a background. Only its painted rail or label answers a click.
        for segment in segments.iter().filter(|segment| !segment.is_long) {
            assert!(matches!(
                &geometry.hit_test(segment.rect.x, segment.rect.y),
                CalendarHitTarget::ExistingEvent { event_id }
                    if event_id == &events[segment.event_index].id
            ));
        }

        assert_week_keeps_seven_timed_events(&mut app, area);

        // The segment list is the paint order consumed by hit testing.
        assert!(matches!(
            &geometry.hit_test(qnap.rect.x, qnap.rect.y),
            CalendarHitTarget::ExistingEvent { event_id } if event_id == &qnap.event_id
        ));

        let mut terminal = Terminal::new(TestBackend::new(160, 60)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        let maxim_top = segments
            .iter()
            .filter(|segment| segment.event_index == maxim_index)
            .map(|segment| segment.rect.y)
            .min()
            .unwrap();
        let sven_top = segments
            .iter()
            .filter(|segment| segment.event_index == sven_index)
            .map(|segment| segment.rect.y)
            .min()
            .unwrap();
        let buffer = terminal.backend().buffer();
        // Day presentation has exactly one dedicated rail strip immediately
        // after the time axis. Its rails are continuous runs, while normal
        // appointments retain their original main-content geometry. The grid
        // shows the whole day, so the rail of Maxim starts with its top corner.
        assert_eq!(buffer[(geometry.timed_area.x, maxim_top)].symbol(), "┌");
        assert_eq!(buffer[(geometry.timed_area.x, maxim_top + 1)].symbol(), "│");
        assert_eq!(buffer[(geometry.timed_area.x + 1, sven_top)].symbol(), "┌");
        assert!(qnap_segment.rect.x >= geometry.timed_area.x + 2);
        assert_eq!(
            app.snapshot.events[0].calendar_id, app.snapshot.events[1].calendar_id,
            "the two long events intentionally share a calendar color fixture"
        );
        assert_august_27_day_contents(&contents);
    }

    /// Keeps the Week check of the August 27 fixture out of the long Day test body.
    fn assert_week_keeps_seven_timed_events(app: &mut App, area: Rect) {
        app.view = View::Week;
        let Some(CalendarHitGeometry::Week(week_geometry)) = calendar_hit_geometry(app, area)
        else {
            panic!("week geometry must be available");
        };
        assert_eq!(
            week_geometry
                .event_regions
                .iter()
                .filter(|region| region.event_id != "sommerferien")
                .map(|region| region.event_id.as_str())
                .collect::<std::collections::HashSet<_>>()
                .len(),
            7
        );
        app.view = View::Day;
    }

    #[tokio::test]
    async fn a_long_event_that_starts_above_the_viewport_gets_a_clipped_rail() {
        let mut app = august_27_mixed_event_app().await;
        app.view = View::Day;
        // Nine grid rows of one hour each. A start at 12:00 keeps midnight below the grid, so
        // the layout does not move the start up, and the morning events are above the view.
        app.scroll_timeline(12 * 60);
        let mut terminal = Terminal::new(TestBackend::new(160, 14)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(
            contents.contains('↑'),
            "a clipped Day rail needs a continuous-run start marker: {contents:?}"
        );
    }

    /// Keeps the text assertions on the rendered August 27 Day buffer out of the long test body.
    fn assert_august_27_day_contents(contents: &str) {
        for title in [
            "Maxim Granitskiy-Vacation",
            "Sven Olde Daalhuis-Homeoffice",
            "Veronica - Music",
            "QNAP Festplatte Dima Disk 1",
            "Dev Stand-up",
            "Service Review: Tickets in Jira (Cloudvoid and Bestex)",
            "Service Review: Cloudvoid (ConnectWise tickets)",
        ] {
            assert!(
                contents.contains(title),
                "{title:?} must remain visible in the final timeline buffer: {contents:?}"
            );
        }
        assert!(
            contents.contains("Maxim Granitskiy-Vacation"),
            "long-event title must remain discoverable: {contents:?}"
        );
        assert!(
            contents.contains("┌Sven Olde Daalhuis-Homeoffice  08:00–17:00"),
            "long events need one sparse duration label: {contents:?}"
        );
        assert_eq!(contents.matches("Maxim Granitskiy-Vacation").count(), 1);
        assert_eq!(contents.matches("Sven Olde Daalhuis-Homeoffice").count(), 1);
        assert!(!contents.contains("│1") && !contents.contains("│2"));
        assert!(
            !contents.contains("Dev Stand-uptte Dima Disk 1"),
            "a short label must not retain the suffix of an earlier paint: {contents:?}"
        );
        for hour in 24..=35 {
            assert!(
                !contents.contains(&format!("{hour:02}:00")),
                "timeline must stop at the local day boundary: {contents:?}"
            );
        }
    }

    #[tokio::test]
    async fn compact_timeline_keeps_qnap_and_dev_on_separate_painted_rows() {
        let mut app = august_27_mixed_event_app().await;
        app.view = View::Day;
        // At this height the 13-hour window fits in 30-minute rows. The day
        // starts at 08:00, and the rest of the day scrolls.
        let area = Rect::new(0, 0, 160, 35);
        let Some(CalendarHitGeometry::Day(geometry)) = calendar_hit_geometry(&app, area) else {
            panic!("day geometry must be available");
        };
        assert_eq!(geometry.viewport.minutes_per_row, 30);
        assert_eq!(geometry.viewport.start_minute, 8 * 60);

        let find_region = |title: &str| {
            let event = app
                .snapshot
                .events
                .iter()
                .find(|event| event.title == title)
                .unwrap();
            geometry
                .event_regions
                .iter()
                .find(|region| region.event_id == event.id)
                .unwrap()
        };
        let qnap = find_region("QNAP Festplatte Dima Disk 1");
        let standup = find_region("Dev Stand-up");
        assert_eq!(qnap.rect.height, 1);
        assert_eq!(standup.rect.height, 1);
        assert_ne!(qnap.rect.y, standup.rect.y);

        let mut terminal = Terminal::new(TestBackend::new(160, 35)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(contents.contains("QNAP Festplatte Dima Disk 1"));
        assert!(contents.contains("Dev Stand-up"));
        assert!(
            contents.contains("↓"),
            "a long event continuing below a compact viewport needs a cue: {contents:?}"
        );
        assert!(!contents.contains("Dev Stand-uptte Dima Disk 1"));
    }

    #[test]
    fn week_navigation_rerenders_the_visible_seven_day_window() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.view = View::Week;
        app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();

        // The day header row of the grid names the visible days. A status can hide the footer.
        let first_day = |app: &App| {
            let start = app.view_range().0.with_timezone(&ClockZone::Machine);
            format!("{} {}", start.format("%a"), start.day())
        };
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let before = first_day(&app);
        assert!(rendered(&terminal).contains(&before));

        app.handle_key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE));
        let after = first_day(&app);
        assert_ne!(before, after);
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let screen = rendered(&terminal);
        assert!(screen.contains(&after), "{screen:?}");
    }

    #[tokio::test]
    async fn timeline_caps_unrenderable_overlap_columns_to_the_terminal_width() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let base = backend
            .events(
                Utc::now() - Duration::days(7),
                Utc::now() + Duration::days(7),
                &[],
            )
            .await
            .unwrap()
            .into_iter()
            .find(|event| !event.all_day)
            .unwrap();
        // More concurrent events than a week-cell can render side-by-side
        // must be safely clipped rather than producing an out-of-frame rect.
        let events = (0..200)
            .map(|index| {
                let mut event = base.clone();
                event.id = format!("overlap-{index}");
                event.title = format!("Overlap {index}");
                event
            })
            .collect();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events,
                authorization: AuthorizationStatus::FullAccess,
                updated_at: None,
            },
        );
        app.view = View::Week;
        app.active_date = base.start.with_timezone(&ClockZone::Machine).date_naive();

        let mut terminal = Terminal::new(TestBackend::new(160, 48)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(calendar_hit_geometry(&app, Rect::new(0, 0, 160, 48)).is_some());
    }
}
