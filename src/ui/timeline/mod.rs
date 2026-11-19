mod events;
use jiff::civil::Date;
#[cfg(test)]
mod tests;

use super::calendar_colors::CalendarColors;
use super::drag_preview::{draw_drag_ghost_rect, draw_drag_preview};
use super::text::{
    TOO_SMALL_HINT, content_block, display_width, draw_empty, fit_timeline_label, hour_text,
};
use super::theme::{
    emphasis_style, event_style, is_weekend, palette, selection_style, today_shade_style,
    today_style, weekend_style,
};
use crate::{
    app::{App, DragPreview, FrameView},
    layout::TimelineLayout,
    model::Event,
};
use events::{draw_thin_now_lines, draw_timeline_events, draw_today_now_line};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Modifier, Style},
    widgets::{Block, Borders, Paragraph},
};

/// Draws the time grids of a day level or the Fortnight. `TimelineLayout` picks the days from the
/// zoom. The visible events, the grids and the drag preview come from the `FrameView`.
pub(super) fn draw_timeline_view(frame: &mut Frame<'_>, app: &App, view: &FrameView, area: Rect) {
    let ghosts = draw_timeline(frame, app, view, area);
    draw_drag_preview(frame, app, view.drag_preview(), area, &ghosts);
}

/// Paints the view block, then each grid from the layouts that the hit testing also uses. It
/// gives the drag ghost rects, so that the preview box does not cover them.
fn draw_timeline(frame: &mut Frame<'_>, app: &App, view: &FrameView, area: Rect) -> Vec<Rect> {
    let block = content_block();
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let events = view.events(app);
    let Some(layouts) = view
        .timeline()
        .filter(|layouts| layouts.iter().all(TimelineLayout::fits_width))
    else {
        draw_empty(
            frame,
            inner,
            "The time grid needs more space",
            TOO_SMALL_HINT,
        );
        return Vec::new();
    };
    draw_grid_rules(frame, inner, layouts);
    let preview = view.drag_preview();
    let colors = CalendarColors::new(&app.snapshot.calendars);
    layouts
        .iter()
        .flat_map(|layout| draw_timeline_grid(frame, app, &events, &colors, preview, layout))
        .collect()
}

/// Paints a muted rule in the gap row below each grid that has another grid under it, so that
/// the weeks of the Fortnight read as two blocks.
fn draw_grid_rules(frame: &mut Frame<'_>, inner: Rect, layouts: &[TimelineLayout]) {
    for layout in layouts.iter().rev().skip(1) {
        frame.render_widget(
            Block::default()
                .borders(Borders::TOP)
                .border_style(Style::default().fg(palette().border_muted)),
            Rect::new(inner.x, layout.inner.bottom(), inner.width, 1),
        );
    }
}

/// Paints one time grid: the headers, the all-day lanes, the rows, the events and the ghost.
fn draw_timeline_grid(
    frame: &mut Frame<'_>,
    app: &App,
    events: &[&Event],
    colors: &CalendarColors,
    preview: Option<&DragPreview>,
    layout: &TimelineLayout,
) -> Vec<Rect> {
    draw_day_shades(frame, app, layout);
    draw_timeline_day_headers(frame, app, layout);
    if layout.all_day_rows > 0 {
        draw_timeline_all_day(frame, app, events, colors, layout);
    }
    draw_timeline_grid_rows(frame, app, layout);
    draw_thin_now_lines(frame, app, layout);
    draw_timeline_events(frame, app, events, colors, layout);
    draw_today_now_line(frame, app, layout);
    draw_drag_ghost(frame, preview, layout)
}

/// Shades the column of today and the columns of the Saturdays and the Sundays before the
/// glyphs. The glyphs keep their own foreground on that background. The today shade wins.
fn draw_day_shades(frame: &mut Frame<'_>, app: &App, layout: &TimelineLayout) {
    let today = app.clock.today();
    for (index, day) in layout.days.iter().enumerate() {
        let shade = if *day == today {
            today_shade_style()
        } else if is_weekend(*day) {
            weekend_style()
        } else {
            continue;
        };
        frame.render_widget(Block::default().style(shade), layout.day_column(index));
    }
}

/// Paints the proposed slot or days of a drag over the grid, so that the target is visible.
fn draw_drag_ghost(
    frame: &mut Frame<'_>,
    preview: Option<&DragPreview>,
    layout: &TimelineLayout,
) -> Vec<Rect> {
    let Some(preview) = preview.filter(|preview| preview.moves_event()) else {
        return Vec::new();
    };
    let rects = match preview {
        DragPreview::Timed {
            proposed_start,
            proposed_end,
            ..
        } => layout.range_rects(*proposed_start, *proposed_end),
        DragPreview::AllDay {
            proposed_start_date,
            proposed_end_date_exclusive,
            ..
        } => layout.all_day_range_rects(*proposed_start_date, *proposed_end_date_exclusive),
    };
    for rect in &rects {
        draw_drag_ghost_rect(frame, preview.title(), *rect);
    }
    rects
}

/// The narrowest day column that shows the full all-day labels.
const FULL_LABEL_COLUMN_WIDTH: u16 = 24;

/// Tells whether the all-day labels must fit narrow day columns.
fn compact_week_labels(layout: &TimelineLayout) -> bool {
    layout
        .day_columns()
        .first()
        .is_some_and(|column| column.width < FULL_LABEL_COLUMN_WIDTH)
}

/// Gives the ISO week for the corner. The time grid is a rolling window of days. It names the
/// week of its middle day: the only day of one column, the fourth day of seven. Each Fortnight
/// grid names its own week.
fn timeline_iso_week(layout: &TimelineLayout) -> Option<u32> {
    let index = layout.days.len() / 2;
    layout
        .days
        .get(index)
        .map(|day| u32::from(day.iso_week_date().week().unsigned_abs()))
}

/// Paints the day headers. The header of today has the today style and its name between two
/// triangles. The header of the selected day has a `▶`. The corner above the time labels shows
/// the ISO week of the view.
fn draw_timeline_day_headers(frame: &mut Frame<'_>, app: &App, layout: &TimelineLayout) {
    if let Some(week) = timeline_iso_week(layout) {
        let label_column = layout.label_column();
        frame.render_widget(
            Paragraph::new(format!("W{week:02}")).style(Style::default().fg(palette().muted)),
            Rect::new(label_column.x, layout.inner.y, label_column.width, 1),
        );
    }
    let today = app.clock.today();
    for (index, day) in layout.days.iter().enumerate() {
        // The today mark wins over the selection mark.
        let (mark, style) = if *day == today {
            (HeaderMark::Today, today_style())
        } else if *day == app.active_date {
            (
                HeaderMark::Selected,
                selection_style().add_modifier(Modifier::BOLD),
            )
        } else {
            (HeaderMark::Plain, emphasis_style())
        };
        let header = layout.day_header(index);
        frame.render_widget(
            Paragraph::new(day_header_text(*day, mark, header.width))
                .alignment(Alignment::Center)
                .style(style),
            header,
        );
    }
}

/// The mark of a day header.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeaderMark {
    Plain,
    Selected,
    Today,
}

/// Gives the header text of a day. Today is `▶ WED 14 ◀`, so that both triangles point to its
/// name. A narrow column drops the triangles, so that the date stays whole.
fn day_header_text(day: Date, mark: HeaderMark, width: u16) -> String {
    let label = format!("{} {}", day.strftime("%a"), day.day());
    let (label, marked) = match mark {
        HeaderMark::Plain => return label,
        HeaderMark::Selected => (format!("▶ {label}"), label),
        HeaderMark::Today => {
            let label = label.to_uppercase();
            (format!("▶ {label} ◀"), label)
        }
    };
    if display_width(&label) <= usize::from(width) {
        label
    } else {
        marked
    }
}

/// Keeps the all-day lanes apart from the timed grid, because they use their own row budget.
fn draw_timeline_all_day(
    frame: &mut Frame<'_>,
    app: &App,
    events: &[&Event],
    colors: &CalendarColors,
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
                let color = colors.of_event(event);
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

/// Mark of a full hour: a solid line at the top edge, so it marks the start of its row.
const HOUR_MARK: &str = "▔";
/// Mark of a row inside an hour: two dots at the top edge, like the hour mark.
const ROW_MARK: &str = "⠉";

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
                Paragraph::new(if major { HOUR_MARK } else { ROW_MARK })
                    .style(Style::default().fg(palette().grid)),
                Rect::new(column.x, y, column.width, 1),
            );
        }
    }
}
