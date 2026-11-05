use super::drag_preview::{draw_drag_ghost_rect, draw_drag_preview};
use super::text::{
    TOO_SMALL_HINT, content_block, display_width, draw_empty, iso_week_of_row, time_text,
    truncate_display_width,
};
use super::theme::{
    accent_style, event_color, event_style, is_weekend, palette, selection_style, weekend_style,
};
use crate::{
    app::{App, ClockZone, DragPreview, Zoom},
    layout::{DayGridLayout, MonthCellLayout, day_grid_layout, month_row_budget},
    model::Event,
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveTime, Utc};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Paragraph},
};

fn month_event_continues_from_previous(event: &Event, date: NaiveDate, zone: ClockZone) -> bool {
    event.all_day_date_range().map_or_else(
        || event.start.with_timezone(&zone).date_naive() < date,
        |(start, _)| start < date,
    )
}

/// The narrowest cell that has room for a title after the `›` of a continued event.
const CONTINUED_TITLE_MIN_WIDTH: u16 = 12;

/// The free columns that a location needs before a Fortnight row shows it.
const LOCATION_MIN_WIDTH: usize = 8;

/// Tells if the day belongs to the grid window. The Month level mutes the days of other months.
/// Every Fortnight cell belongs to the window.
fn cell_in_window(app: &App, date: NaiveDate) -> bool {
    app.zoom != Zoom::Month || date.month() == app.active_date.month()
}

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

/// Gives the location text that follows a timed title. Only the tall Fortnight cells show it, and
/// only when at least `LOCATION_MIN_WIDTH` columns are left after the title.
fn location_suffix(app: &App, event: &Event, label: &str, width: u16) -> Option<String> {
    if app.zoom != Zoom::Fortnight || event.all_day || event.location.trim().is_empty() {
        return None;
    }
    let left = usize::from(width).saturating_sub(display_width(label) + 1);
    (left >= LOCATION_MIN_WIDTH).then(|| {
        let location = event
            .location
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        format!(" {}", truncate_display_width(&location, left))
    })
}

/// Builds the row of one event: the label in the event color, then the muted location.
fn month_event_line(
    app: &App,
    event: &Event,
    date: NaiveDate,
    selected: bool,
    width: u16,
) -> Line<'static> {
    let label = month_event_label(app, event, date, selected, width);
    let color = event_color(app, event);
    let style = if selected {
        event_style(color, true)
    } else {
        Style::default().fg(color)
    };
    let suffix = location_suffix(app, event, &label, width);
    let mut spans = vec![Span::styled(label, style)];
    // A selected row keeps its highlight over the location. Other rows mute the location.
    let suffix_style = if selected {
        style
    } else {
        Style::default().fg(palette().muted)
    };
    spans.extend(suffix.map(|text| Span::styled(text, suffix_style)));
    Line::from(spans)
}

pub(super) fn draw_month(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let block = content_block();
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(layout) = day_grid_layout(app, area) else {
        draw_empty(
            frame,
            inner,
            "The day grid needs more space",
            TOO_SMALL_HINT,
        );
        return;
    };
    let week_column = layout.week_number_column;
    frame.render_widget(
        Paragraph::new("Wk")
            .alignment(Alignment::Center)
            .style(Style::default().fg(palette().muted)),
        Rect::new(week_column.x, layout.inner.y, week_column.width, 1),
    );
    // Both grids start at the configured week start.
    for (index, column) in layout.day_columns.iter().enumerate() {
        let date = layout.start + Duration::days(i64::try_from(index).unwrap_or_default());
        frame.render_widget(
            Paragraph::new(date.format("%a").to_string())
                .alignment(Alignment::Center)
                .style(Style::default().fg(palette().muted)),
            Rect::new(column.x, layout.inner.y, column.width, 1),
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
        draw_month_cell(frame, app, cell, layout.start, selected_id);
    }
    let ghosts = draw_month_drag_ghost(frame, app, &layout);
    draw_drag_preview(frame, app, area, &ghosts);
}

/// Paints the target cells of a drag. A timed drag covers the cells of its new local dates.
fn draw_month_drag_ghost(frame: &mut Frame<'_>, app: &App, layout: &DayGridLayout) -> Vec<Rect> {
    let Some(preview) = app.drag_preview().filter(DragPreview::moves_event) else {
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
    grid_start: NaiveDate,
    selected_id: Option<&str>,
) {
    let events = app.month_cell_events(cell.date);
    // Every draw paints every cell, so that a shorter label leaves no stale glyph behind.
    frame.render_widget(
        Block::default()
            .borders(Borders::TOP | Borders::LEFT)
            .border_style(Style::default().fg(palette().border_muted)),
        cell.rect,
    );
    if is_weekend(cell.date) {
        // The shade goes under the glyphs. The content excludes the grid edges of the cell.
        frame.render_widget(Block::default().style(weekend_style()), cell.content);
    }
    if cell.content.height == 0 || cell.content.width == 0 {
        draw_collapsed_cell(frame, app, cell, events.len());
        return;
    }
    draw_cell_date(frame, app, cell, grid_start, events.len());
    draw_cell_events(frame, app, cell, &events, selected_id);
}

/// Draws the day number and the event count of a cell that has no room for content rows.
fn draw_collapsed_cell(
    frame: &mut Frame<'_>,
    app: &App,
    cell: &MonthCellLayout,
    event_count: usize,
) {
    let in_month = cell_in_window(app, cell.date);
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
    frame.render_widget(
        Paragraph::new(format!("{marker}{}{count}", cell.date.day())).style(Style::default().fg(
            if in_month {
                palette().text
            } else {
                palette().muted
            },
        )),
        cell.rect,
    );
}

/// Gives the day number. The first day of a month and the first cell of the grid add the month
/// name, for example `1 Feb`.
fn date_text(date: NaiveDate, grid_start: NaiveDate) -> String {
    if date.day() == 1 || date == grid_start {
        date.format("%-d %b").to_string()
    } else {
        date.day().to_string()
    }
}

/// Draws the first row of a cell: the day number with a marker for the active day or today.
fn draw_cell_date(
    frame: &mut Frame<'_>,
    app: &App,
    cell: &MonthCellLayout,
    grid_start: NaiveDate,
    event_count: usize,
) {
    let in_month = cell_in_window(app, cell.date);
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
    let header = format!("{marker} {}{count}", date_text(cell.date, grid_start));
    frame.render_widget(
        Paragraph::new(truncate_display_width(
            &header,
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
}

/// Draws the event labels under the date, and the count of the events that do not fit.
fn draw_cell_events(
    frame: &mut Frame<'_>,
    app: &App,
    cell: &MonthCellLayout,
    events: &[&Event],
    selected_id: Option<&str>,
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
