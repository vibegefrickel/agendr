use super::modals::draw_drag_preview;
use super::text::{
    TOO_SMALL_HINT, content_block, draw_empty, iso_week_of_row, time_text, truncate_display_width,
};
use super::theme::{accent_style, calendar_color, event_style, palette, selection_style};
use crate::{
    app::{App, ClockZone},
    layout::{MonthCellLayout, month_grid_layout, month_row_budget},
    model::Event,
};
use chrono::Datelike;
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    widgets::{Block, Borders, Paragraph},
};

fn month_event_continues_from_previous(
    event: &Event,
    date: chrono::NaiveDate,
    zone: ClockZone,
) -> bool {
    event.all_day_date_range().map_or_else(
        || event.start.with_timezone(&zone).date_naive() < date,
        |(start, _)| start < date,
    )
}

fn month_event_label(
    app: &App,
    event: &Event,
    date: chrono::NaiveDate,
    selected: bool,
    width: u16,
) -> String {
    let body = if month_event_continues_from_previous(event, date, app.clock.zone()) {
        // Retain an individual occurrence row but avoid repeating a long
        // title in each cell spanned by a multi-day event.
        "›".to_owned()
    } else if event.all_day {
        format!("• {}", event.display_title())
    } else {
        format!(
            "{} {}",
            time_text(app, &event.start.with_timezone(&app.clock.zone())),
            event.display_title()
        )
    };
    truncate_display_width(
        &format!("{}{}", if selected { "▶ " } else { "" }, body),
        usize::from(width),
    )
}

pub(super) fn draw_month(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let block = content_block();
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(layout) = month_grid_layout(app, area) else {
        draw_empty(
            frame,
            inner,
            "The month grid needs more space",
            TOO_SMALL_HINT,
        );
        return;
    };
    let day_names = if app.config.week_start.eq_ignore_ascii_case("sunday") {
        ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"]
    } else {
        ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
    };
    let week_column = layout.week_number_column;
    frame.render_widget(
        Paragraph::new("Wk")
            .alignment(Alignment::Center)
            .style(Style::default().fg(palette().muted)),
        Rect::new(week_column.x, layout.inner.y, week_column.width, 1),
    );
    for (index, name) in day_names.iter().enumerate() {
        frame.render_widget(
            Paragraph::new(*name)
                .alignment(Alignment::Center)
                .style(Style::default().fg(palette().muted)),
            Rect::new(
                layout.day_columns[index].x,
                layout.inner.y,
                layout.day_columns[index].width,
                1,
            ),
        );
    }
    let selected_id = app
        .selected_event_ref()
        .filter(|event| event.occurs_on_in(&app.clock.zone(), app.active_date))
        .map(|event| event.id.as_str());
    for (cell_index, cell) in layout.cells.iter().enumerate() {
        if cell_index % 7 == 0 {
            frame.render_widget(
                Paragraph::new(format!("{:02}", iso_week_of_row(cell.date)))
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(palette().muted)),
                Rect::new(week_column.x, cell.rect.y, week_column.width, 1),
            );
        }
        draw_month_cell(frame, app, cell, selected_id);
    }
    draw_drag_preview(frame, app, area);
}

/// Paints one month cell on its own, so an undersized cell can stop early without a `continue`.
fn draw_month_cell(
    frame: &mut Frame<'_>,
    app: &App,
    cell: &MonthCellLayout,
    selected_id: Option<&str>,
) {
    let in_month = cell.date.month() == app.active_date.month();
    let today = cell.date == app.clock.today();
    let active_date = cell.date == app.active_date;
    let events = app.month_cell_events(cell.date);
    let (shown_count, hidden_count) = month_row_budget(events.len(), cell.content.height);

    // Paint every cell on every draw, including empty content rows, so a
    // shorter replacement label can never leave a stale glyph behind.
    frame.render_widget(
        Block::default()
            .borders(Borders::TOP | Borders::LEFT)
            .border_style(Style::default().fg(palette().border_muted)),
        cell.rect,
    );

    if cell.content.height == 0 || cell.content.width == 0 {
        frame.render_widget(
            Paragraph::new(format!(
                "{}{}{}",
                if active_date { "▶" } else { " " },
                cell.date.day(),
                if events.is_empty() {
                    String::new()
                } else {
                    format!(" +{}", events.len())
                },
            ))
            .style(Style::default().fg(if in_month {
                palette().text
            } else {
                palette().muted
            })),
            cell.rect,
        );
        return;
    }
    let date_header = format!(
        "{} {}{}",
        if active_date {
            "▶"
        } else if today {
            "●"
        } else {
            " "
        },
        cell.date.day(),
        if cell.content.height == 1 && !events.is_empty() {
            format!(" +{}", events.len())
        } else {
            String::new()
        },
    );
    frame.render_widget(
        Paragraph::new(truncate_display_width(
            &date_header,
            usize::from(cell.content.width),
        ))
        .style(if today {
            accent_style()
        } else if active_date {
            selection_style().add_modifier(Modifier::BOLD)
        } else if in_month {
            Style::default().fg(palette().text)
        } else {
            Style::default().fg(palette().muted)
        }),
        Rect::new(cell.content.x, cell.content.y, cell.content.width, 1),
    );
    for (line, event) in events.iter().take(shown_count).enumerate() {
        let selected = selected_id == Some(event.id.as_str());
        let color = calendar_color(app.calendar(&event.calendar_id).map(|c| c.color.as_str()));
        frame.render_widget(
            Paragraph::new(month_event_label(
                app,
                event,
                cell.date,
                selected,
                cell.content.width,
            ))
            .style(if selected {
                event_style(color, true)
            } else {
                Style::default().fg(color)
            }),
            cell.event_row(line),
        );
    }
    if hidden_count > 0 && cell.content.height >= 2 {
        frame.render_widget(
            Paragraph::new(truncate_display_width(
                &format!("+{hidden_count} more"),
                usize::from(cell.content.width),
            ))
            .style(
                Style::default()
                    .fg(palette().muted)
                    .add_modifier(Modifier::BOLD),
            ),
            cell.event_row(shown_count),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{Clock, View},
        config::Config,
        hit_test::{CalendarHitGeometry, CalendarHitTarget},
        model::Snapshot,
        ui::{
            calendar_hit_geometry, draw,
            test_support::{dense_day_app, fixture_local_time, rendered},
        },
    };
    use chrono::{Duration, NaiveDate};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    use ratatui::{Terminal, backend::TestBackend};
    use unicode_width::UnicodeWidthChar;

    #[tokio::test]
    async fn a_sunday_week_row_shows_the_iso_week_of_its_monday() {
        let mut app = dense_day_app(1, false).await;
        app.view = View::Month;
        app.config.week_start = "sunday".into();
        // November 1, 2026 is a Sunday. Monday, November 2 is in ISO week 45.
        app.active_date = NaiveDate::from_ymd_opt(2026, 11, 15).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(contents.contains("45"), "{contents}");
        assert!(!contents.contains("44"), "{contents}");
    }

    #[tokio::test]
    async fn month_cell_reports_dense_event_overflow_inside_the_cell() {
        let mut app = dense_day_app(10, false).await;
        app.view = View::Month;
        assert_eq!(app.visible_events().len(), 10);

        let mut terminal = Terminal::new(TestBackend::new(120, 19)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(
            contents.contains(&format!("▶ {} +10", app.active_date.day())),
            "{contents:?}"
        );
    }

    #[tokio::test]
    async fn month_uses_shared_visible_rows_for_overflow_and_hit_identity() {
        let mut app = dense_day_app(10, false).await;
        app.view = View::Month;
        let area = Rect::new(0, 0, 120, 35);
        let Some(CalendarHitGeometry::Month(geometry)) = calendar_hit_geometry(&app, area) else {
            panic!("month geometry must be available");
        };
        let visible = geometry
            .event_regions
            .iter()
            .filter(|region| region.event_id.starts_with("dense-"))
            .collect::<Vec<_>>();
        assert_eq!(visible.len(), 2, "two rows plus one overflow row fit");
        for region in &visible {
            assert!(matches!(
                &geometry.hit_test(region.rect.x, region.rect.y),
                CalendarHitTarget::ExistingEvent { event_id } if event_id == &region.event_id
            ));
        }

        let hidden_id = "dense-9";
        assert!(
            !visible.iter().any(|region| region.event_id == hidden_id),
            "the overflow marker must not pretend that hidden events have visible rows"
        );
        app.selected_event = app
            .visible_events()
            .iter()
            .position(|event| event.id == hidden_id)
            .unwrap();
        assert_eq!(
            app.selected_event_ref().map(|event| event.id.as_str()),
            Some(hidden_id)
        );

        let mut terminal = Terminal::new(TestBackend::new(120, 35)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let rendered = rendered(&terminal);
        assert!(rendered.contains("+8 more"), "{rendered:?}");
        let prefix = time_text(
            &app,
            &app.snapshot.events[0]
                .start
                .with_timezone(&ClockZone::Machine),
        );
        assert!(
            rendered.contains(&format!("{prefix} Dense ev")),
            "{rendered:?}"
        );
    }

    #[tokio::test]
    async fn month_uses_display_width_truncation_and_clears_replaced_rows() {
        let mut app = dense_day_app(1, false).await;
        app.view = View::Month;
        app.snapshot.events[0].title = "Überprüfung 日本語 calendar title".into();
        let label = month_event_label(&app, &app.snapshot.events[0], app.active_date, false, 12);
        assert!(label.ends_with('…'), "{label:?}");
        assert!(
            label
                .chars()
                .map(|character| UnicodeWidthChar::width(character).unwrap_or(0))
                .sum::<usize>()
                <= 12
        );

        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(rendered(&terminal).contains('…'));
        app.snapshot.events.clear();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(
            !rendered(&terminal).contains("Überprüfung"),
            "a redraw with fewer rows must clear old month text"
        );
    }

    #[tokio::test]
    async fn month_marks_multiday_continuations_without_repeating_titles() {
        let mut app = dense_day_app(1, false).await;
        app.view = View::Month;
        let start = app.active_date;
        {
            let event = &mut app.snapshot.events[0];
            event.id = "month-multiday".into();
            event.title = "Conference".into();
            event.all_day = true;
            event.all_day_start_date = Some(start);
            event.all_day_end_date_exclusive = Some(start + Duration::days(3));
        }
        let event = &app.snapshot.events[0];
        assert_eq!(
            month_event_label(&app, event, start, false, 30),
            "• Conference"
        );
        assert_eq!(
            month_event_label(&app, event, start + Duration::days(1), false, 30),
            "›"
        );

        let Some(CalendarHitGeometry::Month(geometry)) =
            calendar_hit_geometry(&app, Rect::new(0, 0, 120, 40))
        else {
            panic!("month geometry must be available");
        };
        assert_eq!(
            geometry
                .event_regions
                .iter()
                .filter(|region| region.event_id == "month-multiday")
                .count(),
            3
        );
    }

    #[tokio::test]
    async fn month_cells_and_event_rows_stay_in_bounds_on_narrow_and_wide_terminals() {
        let mut app = dense_day_app(4, false).await;
        app.view = View::Month;
        for (width, height) in [(80, 24), (180, 52)] {
            let area = Rect::new(0, 0, width, height);
            let Some(CalendarHitGeometry::Month(geometry)) = calendar_hit_geometry(&app, area)
            else {
                panic!("month geometry must fit {width}x{height}");
            };
            for region in &geometry.event_regions {
                let cell = geometry
                    .cells
                    .iter()
                    .find(|cell| cell.rect.contains(region.rect.x, region.rect.y))
                    .unwrap_or_else(|| panic!("{} escaped its month cell", region.event_id));
                assert!(
                    region.rect.x.saturating_add(region.rect.width)
                        <= cell.rect.x.saturating_add(cell.rect.width)
                        && region.rect.y.saturating_add(region.rect.height)
                            <= cell.rect.y.saturating_add(cell.rect.height)
                );
            }
            let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
            terminal.draw(|frame| draw(frame, &app)).unwrap();
            assert!(rendered(&terminal).contains(&app.active_date.day().to_string()));
        }
    }

    #[tokio::test]
    async fn month_marks_today_and_a_visible_selected_occurrence_without_coloring_the_cell() {
        let mut app = dense_day_app(2, false).await;
        app.view = View::Month;
        app.selected_event = 0;
        let area = Rect::new(0, 0, 120, 40);
        let Some(CalendarHitGeometry::Month(geometry)) = calendar_hit_geometry(&app, area) else {
            panic!("month geometry must be available");
        };
        let selected = geometry
            .event_regions
            .iter()
            .find(|region| region.event_id == "dense-0")
            .unwrap();
        let selected_color = calendar_color(
            app.calendar(&app.snapshot.events[0].calendar_id)
                .map(|calendar| calendar.color.as_str()),
        );
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let selected_cell = &terminal.backend().buffer()[(selected.rect.x, selected.rect.y)];
        assert_eq!(selected_cell.symbol(), "▶");
        assert_eq!(selected_cell.bg, selected_color);

        let mut today_app = App::new(Config::default(), Snapshot::default());
        today_app.view = View::Month;
        today_app.active_date = Clock::System.today();
        let Some(CalendarHitGeometry::Month(today_geometry)) =
            calendar_hit_geometry(&today_app, area)
        else {
            panic!("month geometry must be available");
        };
        let today = today_geometry
            .cells
            .iter()
            .find(|cell| cell.date == today_app.active_date)
            .unwrap();
        terminal.draw(|frame| draw(frame, &today_app)).unwrap();
        let today_cell = &terminal.backend().buffer()[(today.rect.x + 1, today.rect.y + 1)];
        assert_eq!(today_cell.symbol(), "▶");
        // Today reverses the accent, so the accent is the background in every terminal theme.
        assert_eq!(today_cell.fg, palette().accent);
        assert!(today_cell.modifier.contains(Modifier::REVERSED));
    }

    #[tokio::test]
    async fn month_tab_follows_the_display_order_of_the_active_cell() {
        let mut app = dense_day_app(3, false).await;
        app.view = View::Month;
        let date = app.active_date;
        let next = date + Duration::days(1);
        // The visible order is by start: all-day, timed, over midnight.
        // The month cell shows multi-day first, then all-day, then timed.
        {
            let event = &mut app.snapshot.events[0];
            event.id = "month-timed".into();
            event.start = fixture_local_time(date, "08:00");
            event.end = fixture_local_time(date, "09:00");
        }
        {
            let event = &mut app.snapshot.events[1];
            event.id = "month-all-day".into();
            event.all_day = true;
            event.all_day_start_date = Some(date);
            event.all_day_end_date_exclusive = Some(next);
            event.start = fixture_local_time(date, "00:00");
            event.end = fixture_local_time(next, "00:00");
        }
        {
            let event = &mut app.snapshot.events[2];
            event.id = "month-over-midnight".into();
            event.start = fixture_local_time(date, "10:00");
            event.end = fixture_local_time(next, "10:00");
        }
        let Some(CalendarHitGeometry::Month(geometry)) =
            calendar_hit_geometry(&app, Rect::new(0, 0, 160, 60))
        else {
            panic!("month geometry must be available");
        };
        let cell = geometry
            .cells
            .iter()
            .find(|cell| cell.date == date)
            .unwrap();
        let displayed = geometry
            .event_regions
            .iter()
            .filter(|region| cell.rect.contains(region.rect.x, region.rect.y))
            .map(|region| region.event_id.clone())
            .collect::<Vec<_>>();
        assert_eq!(
            displayed,
            ["month-over-midnight", "month-all-day", "month-timed"]
        );

        app.selected_event = usize::MAX;
        let mut tabbed = Vec::new();
        for _ in 0..displayed.len() {
            app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
            tabbed.push(app.selected_event_ref().unwrap().id.clone());
        }
        assert_eq!(tabbed, displayed, "Tab must follow the display order");

        let mut back_tabbed = Vec::new();
        for _ in 0..displayed.len() {
            app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
            back_tabbed.push(app.selected_event_ref().unwrap().id.clone());
        }
        let mut expected_back = displayed;
        expected_back.rotate_right(1);
        expected_back.reverse();
        assert_eq!(back_tabbed, expected_back, "BackTab must reverse it");
    }

    #[test]
    fn month_renderer_marks_the_active_date_without_relying_on_color() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.view = View::Month;
        app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();

        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect::<String>();
        assert!(rendered.contains("▶ 10"), "{rendered:?}");
    }
}
