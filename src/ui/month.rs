use super::calendar_colors::CalendarColors;
use super::drag_preview::{draw_drag_ghost_rect, draw_drag_preview};
use super::text::{
    TOO_SMALL_HINT, content_block, display_width, draw_empty, iso_week_of_row, time_text,
    truncate_display_width,
};
use super::theme::{
    event_style, is_weekend, palette, selection_style, title_block_style, today_shade_style,
    today_style, weekend_style,
};
#[cfg(test)]
use crate::layout::day_grid_layout;
use crate::{
    app::{App, ClockZone, DragPreview},
    layout::{DayGridLayout, MonthCellLayout, MonthGrid, month_row_budget},
    model::Event,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Utc};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Paragraph},
};

fn month_event_continues_from_previous(event: &Event, date: NaiveDate, zone: ClockZone) -> bool {
    event.all_day_date_range().map_or_else(
        || event.start.with_timezone(&zone).date_naive() < date,
        |(start, _)| start < date,
    )
}

/// The narrowest cell that has room for a title after the `›` of a continued event.
const CONTINUED_TITLE_MIN_WIDTH: u16 = 12;

/// Gives the text of an event row without the location, cut to the cell width.
fn month_event_label(
    app: &App,
    event: &Event,
    date: NaiveDate,
    selected: bool,
    width: u16,
) -> String {
    truncate_display_width(
        &month_event_text(app, event, date, selected, width),
        usize::from(width),
    )
}

/// Gives the full text of an event row: the marker, then the bullet, the time or the `›`.
fn month_event_text(
    app: &App,
    event: &Event,
    date: NaiveDate,
    selected: bool,
    width: u16,
) -> String {
    let body = if month_event_continues_from_previous(event, date, app.clock.zone()) {
        // A narrow cell keeps one row for the event and drops the title.
        if width >= CONTINUED_TITLE_MIN_WIDTH {
            format!("› {}", event.display_title())
        } else {
            "›".to_owned()
        }
    } else if event.all_day {
        format!("• {}", event.display_title())
    } else {
        format!(
            "{} {}",
            time_text(app, &event.start.with_timezone(&app.clock.zone())),
            event.display_title()
        )
    };
    format!("{}{}", if selected { "▶ " } else { "" }, body)
}

/// Builds the row of one event: the label in the event color.
fn month_event_line(
    app: &App,
    event: &Event,
    date: NaiveDate,
    selected: bool,
    width: u16,
    colors: &CalendarColors,
) -> Line<'static> {
    let label = month_event_label(app, event, date, selected, width);
    let color = colors.of_event(event);
    let style = if selected {
        event_style(color, true)
    } else {
        Style::default().fg(color)
    };
    Line::from(Span::styled(label, style))
}

/// Draws the day grid of the Month level. The grid, its cell events and the drag preview come
/// from the `FrameView`.
pub(super) fn draw_month(
    frame: &mut Frame<'_>,
    app: &App,
    events: &[&Event],
    grid: Option<&MonthGrid>,
    preview: Option<&DragPreview>,
    area: Rect,
) {
    let block = content_block();
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(grid) = grid else {
        draw_empty(
            frame,
            inner,
            "The day grid needs more space",
            TOO_SMALL_HINT,
        );
        return;
    };
    let layout = &grid.layout;
    draw_month_header(frame, app, layout);
    let week_column = layout.week_number_column;
    let selected_id = app
        .selected_event_in(events)
        .filter(|event| event.occurs_on_in(&app.clock.zone(), app.active_date))
        .map(|event| event.id.as_str());
    let colors = CalendarColors::new(&app.snapshot.calendars);
    draw_grid_lines(frame, layout);
    for (cell_index, (cell, events)) in grid.cells(app).enumerate() {
        if cell_index % 7 == 0 {
            frame.render_widget(
                Paragraph::new(format!("{:02}", iso_week_of_row(cell.date)))
                    .alignment(Alignment::Center)
                    .style(Style::default().fg(palette().muted)),
                Rect::new(week_column.x, cell.rect.y, week_column.width, 1),
            );
        }
        draw_month_cell(frame, app, cell, &events, selected_id, &colors);
    }
    let ghosts = draw_month_drag_ghost(frame, app, preview, layout);
    draw_drag_preview(frame, app, preview, area, &ghosts);
}

/// Paints the grid lines of all cells in one pass, so that each crossing gets the box-drawing
/// junction of the lines that meet there. The grid has a line on all four sides.
fn draw_grid_lines(frame: &mut Frame<'_>, layout: &DayGridLayout) {
    let (Some(first), Some(last)) = (layout.cells.first(), layout.cells.last()) else {
        return;
    };
    let xs = layout
        .cells
        .iter()
        .take(7)
        .map(|cell| cell.rect.x)
        .chain([last.rect.right()])
        .collect::<Vec<_>>();
    let ys = layout
        .cells
        .iter()
        .step_by(7)
        .map(|cell| cell.rect.y)
        .chain([last.rect.bottom()])
        .collect::<Vec<_>>();
    let style = Style::default().fg(palette().border_muted);
    let buffer = frame.buffer_mut();
    for y in first.rect.y..=last.rect.bottom() {
        for x in first.rect.x..=last.rect.right() {
            let column = xs.iter().position(|line| *line == x);
            let row = ys.iter().position(|line| *line == y);
            let glyph = match (column, row) {
                (Some(column), Some(row)) => grid_junction(
                    (row > 0, row + 1 < ys.len()),
                    (column > 0, column + 1 < xs.len()),
                ),
                (Some(_), None) => "│",
                (None, Some(_)) => "─",
                (None, None) => continue,
            };
            if let Some(cell) = buffer.cell_mut((x, y)) {
                cell.set_symbol(glyph).set_style(style);
            }
        }
    }
}

/// Gives the box-drawing glyph of a crossing from the lines that leave it: `(up, down)` and
/// `(left, right)`.
fn grid_junction(vertical: (bool, bool), horizontal: (bool, bool)) -> &'static str {
    match (vertical, horizontal) {
        ((false, true), (false, true)) => "┌",
        ((false, true), (true, true)) => "┬",
        ((false, true), (true, false)) => "┐",
        ((true, true), (false, true)) => "├",
        ((true, true), (true, false)) => "┤",
        ((true, false), (false, true)) => "└",
        ((true, false), (true, true)) => "┴",
        ((true, false), (true, false)) => "┘",
        _ => "┼",
    }
}

/// Paints the name of the month as a block above the grid, then the week column label and the
/// weekday names.
fn draw_month_header(frame: &mut Frame<'_>, app: &App, layout: &DayGridLayout) {
    let title = format!(" {} ", app.active_date.format("%B %Y")).to_uppercase();
    frame.render_widget(
        Paragraph::new(Span::styled(title, title_block_style())).alignment(Alignment::Center),
        layout.title,
    );
    let week_column = layout.week_number_column;
    let muted = Style::default().fg(palette().muted);
    frame.render_widget(
        Paragraph::new("Wk")
            .alignment(Alignment::Center)
            .style(muted),
        Rect::new(week_column.x, layout.weekday_y, week_column.width, 1),
    );
    for (index, column) in layout.day_columns.iter().enumerate() {
        let date = layout.start + Duration::days(i64::try_from(index).unwrap_or_default());
        frame.render_widget(
            Paragraph::new(date.format("%a").to_string())
                .alignment(Alignment::Center)
                .style(muted),
            Rect::new(column.x, layout.weekday_y, column.width, 1),
        );
    }
}

/// Paints the target cells of a drag. A timed drag covers the cells of its new local dates.
fn draw_month_drag_ghost(
    frame: &mut Frame<'_>,
    app: &App,
    preview: Option<&DragPreview>,
    layout: &DayGridLayout,
) -> Vec<Rect> {
    let Some(preview) = preview.filter(|preview| preview.moves_event()) else {
        return Vec::new();
    };
    let (start_date, end_date_exclusive) = match &preview {
        DragPreview::AllDay {
            proposed_start_date,
            proposed_end_date_exclusive,
            ..
        } => (*proposed_start_date, *proposed_end_date_exclusive),
        DragPreview::Timed {
            proposed_start,
            proposed_end,
            ..
        } => timed_date_range(app.clock.zone(), *proposed_start, *proposed_end),
    };
    let rects = layout.range_rects(start_date, end_date_exclusive);
    for rect in &rects {
        draw_drag_ghost_rect(frame, preview.title(), *rect);
    }
    rects
}

/// Gives the local dates of a timed interval with an exclusive end, so that the ghost covers
/// the same cells as the event. An end at 00:00 does not reach into the next day.
fn timed_date_range(
    zone: ClockZone,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> (NaiveDate, NaiveDate) {
    let start_date = start.with_timezone(&zone).date_naive();
    let local_end = end.with_timezone(&zone);
    let last_date = if end > start && local_end.time() == NaiveTime::MIN {
        local_end.date_naive().pred_opt().unwrap_or(NaiveDate::MIN)
    } else {
        local_end.date_naive()
    };
    let last_date = last_date.max(start_date);
    let end_date_exclusive = last_date.succ_opt().unwrap_or(last_date);
    (start_date, end_date_exclusive)
}

/// Paints one month cell on its own, so an undersized cell can stop early without a `continue`.
fn draw_month_cell(
    frame: &mut Frame<'_>,
    app: &App,
    cell: &MonthCellLayout,
    events: &[&Event],
    selected_id: Option<&str>,
    colors: &CalendarColors,
) {
    // A day of another month stays empty: the grid shows one month only.
    if !cell.in_month {
        return;
    }
    // The shade goes under the glyphs. The content excludes the grid lines of the cell. The
    // today shade wins over the weekend shade.
    let shade = if cell.date == app.clock.today() {
        Some(today_shade_style())
    } else {
        is_weekend(cell.date).then(weekend_style)
    };
    if let Some(shade) = shade {
        frame.render_widget(Block::default().style(shade), cell.content);
    }
    if cell.content.height == 0 || cell.content.width == 0 {
        draw_collapsed_cell(frame, app, cell, events.len());
        return;
    }
    draw_cell_date(frame, app, cell, events.len());
    draw_cell_events(frame, app, cell, events, selected_id, colors);
}

/// Draws the day number and the event count of a cell that has no room for content rows. The
/// text sits on the grid line of the cell, and today keeps its today style.
fn draw_collapsed_cell(
    frame: &mut Frame<'_>,
    app: &App,
    cell: &MonthCellLayout,
    event_count: usize,
) {
    let marker = if cell.date == app.active_date {
        "▶"
    } else {
        " "
    };
    let count = if event_count == 0 {
        String::new()
    } else {
        format!(" +{event_count}")
    };
    let style = if cell.date == app.clock.today() {
        today_style()
    } else {
        Style::default().fg(palette().text)
    };
    let text = format!("{marker}{}{count}", cell.date.day());
    let width = u16::try_from(display_width(&text)).unwrap_or(u16::MAX);
    frame.render_widget(
        Paragraph::new(text).style(style),
        Rect::new(cell.rect.x, cell.rect.y, width.min(cell.rect.width), 1),
    );
}

/// Draws the first row of a cell: the day number with a marker for the active day or today.
fn draw_cell_date(frame: &mut Frame<'_>, app: &App, cell: &MonthCellLayout, event_count: usize) {
    let today = cell.date == app.clock.today();
    let active_date = cell.date == app.active_date;
    let marker = if active_date {
        "▶"
    } else if today {
        "●"
    } else {
        " "
    };
    // A one-row cell has no room for the hidden events, so the header shows their count.
    let count = if cell.content.height == 1 && event_count > 0 {
        format!(" +{event_count}")
    } else {
        String::new()
    };
    let header = format!("{marker} {}{count}", cell.date.day());
    frame.render_widget(
        Paragraph::new(truncate_display_width(
            &header,
            usize::from(cell.content.width),
        ))
        .style(if today {
            today_style()
        } else if active_date {
            selection_style().add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(palette().text)
        }),
        Rect::new(cell.content.x, cell.content.y, cell.content.width, 1),
    );
}

/// Draws the event labels under the date, and the count of the events that do not fit.
fn draw_cell_events(
    frame: &mut Frame<'_>,
    app: &App,
    cell: &MonthCellLayout,
    events: &[&Event],
    selected_id: Option<&str>,
    colors: &CalendarColors,
) {
    let (shown_count, hidden_count) = month_row_budget(events.len(), cell.content.height);
    for (line, event) in events.iter().take(shown_count).enumerate() {
        let selected = selected_id == Some(event.id.as_str());
        frame.render_widget(
            Paragraph::new(month_event_line(
                app,
                event,
                cell.date,
                selected,
                cell.content.width,
                colors,
            )),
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
mod tests;
