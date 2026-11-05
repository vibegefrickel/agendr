use crate::{
    app::{App, ClockZone},
    layout::{TimelineLayout, TimelineRun, timed_items, timeline_runs, timeline_segments},
    model::Event,
    ui::{
        calendar_colors::CalendarColors,
        text::{fit_label_lines, time_text, truncate_display_width},
        theme::{event_edge_style, event_style, palette},
    },
};
use chrono::{DateTime, Timelike};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    widgets::{Block, Paragraph},
};

/// The glyphs of the left and the right edge of an event box.
const LEFT_EDGE: &str = "▌";
const RIGHT_EDGE: &str = "▐";

/// Paints the timed events per day, because each day column has its own segment layout.
pub(super) fn draw_timeline_events(
    frame: &mut Frame<'_>,
    app: &App,
    events: &[&Event],
    colors: &CalendarColors,
    layout: &TimelineLayout,
) {
    let now = app.clock.zoned_now();
    for (day_index, day) in layout.days.iter().enumerate() {
        let cell = layout.day_cell(day_index);
        if *day == now.date_naive() {
            draw_now_marker(frame, &now, layout, cell);
        }
        let items = timed_items(app.clock.zone(), events, *day);
        let segments = timeline_segments(events, &items, cell, layout.viewport);
        for run in timeline_runs(&segments) {
            let event = events[run.event_index];
            draw_run(frame, app, event, &run, colors.of_event(event));
        }
    }
}

/// Paints the line of the current time in the column of today.
fn draw_now_marker(
    frame: &mut Frame<'_>,
    now: &DateTime<ClockZone>,
    layout: &TimelineLayout,
    cell: Rect,
) {
    let minute = u16::try_from(now.hour() * 60 + now.minute()).unwrap_or(u16::MAX);
    let Some(row) = layout.viewport.row_for(minute) else {
        return;
    };
    frame.render_widget(
        Paragraph::new("━━━━ now").style(
            Style::default()
                .fg(palette().error)
                .add_modifier(Modifier::BOLD),
        ),
        Rect::new(cell.x, cell.y + row, cell.width, 1),
    );
}

/// Paints one run as a box in the calendar color with an edge on each side. The first run of
/// an event holds its title, wrapped into the rows between the edges. The long runs come first,
/// so that a short event stays on top.
fn draw_run(frame: &mut Frame<'_>, app: &App, event: &Event, run: &TimelineRun, color: Color) {
    let selected = run.event_index == app.selected_event;
    let style = event_style(color, selected);
    // A Paragraph writes only its glyphs. The fill clears the cells of an earlier event.
    frame.render_widget(Block::default().style(style), run.rect);
    draw_edges(frame, run.rect, event_edge_style(color, selected));
    let inner = box_inner(run.rect);
    if run.labeled {
        frame.render_widget(
            Paragraph::new(run_label_lines(app, event, run, selected, inner).join("\n"))
                .style(style),
            inner,
        );
    }
    if run.clipped.bottom && inner.width > 0 && inner.height > 0 {
        frame.render_widget(
            Paragraph::new("↓").style(style),
            Rect::new(inner.x + inner.width - 1, inner.y + inner.height - 1, 1, 1),
        );
    }
}

/// Paints the edge glyphs of a box. A one-column box has only the left edge.
fn draw_edges(frame: &mut Frame<'_>, rect: Rect, style: Style) {
    if rect.width == 0 {
        return;
    }
    draw_edge_column(frame, rect.x, rect, LEFT_EDGE, style);
    if rect.width > 1 {
        draw_edge_column(frame, rect.right() - 1, rect, RIGHT_EDGE, style);
    }
}

/// Writes one edge glyph into each row of a box in column `x`. It writes the cells directly,
/// because a text of one glyph per row costs an allocation for each box in each frame.
fn draw_edge_column(frame: &mut Frame<'_>, x: u16, rect: Rect, glyph: &str, style: Style) {
    let buffer = frame.buffer_mut();
    for y in rect.top()..rect.bottom() {
        if let Some(cell) = buffer.cell_mut((x, y)) {
            cell.set_symbol(glyph).set_style(style);
        }
    }
}

/// Gives the text area of a box: the rows between the two edges.
pub(super) fn box_inner(rect: Rect) -> Rect {
    Rect::new(
        rect.x.saturating_add(1),
        rect.y,
        rect.width.saturating_sub(2),
        rect.height,
    )
}

/// Builds the rows of a label. A long event adds its times, because its box spans hours. The
/// last row keeps a column free for the `↓` cue of a run that continues below the view.
fn run_label_lines(
    app: &App,
    event: &Event,
    run: &TimelineRun,
    selected: bool,
    inner: Rect,
) -> Vec<String> {
    let mut label = run_label(event.display_title(), selected, run.clipped.top);
    if run.is_long {
        let zone = app.clock.zone();
        let start = time_text(app, &event.start.with_timezone(&zone));
        let end = time_text(app, &event.end.with_timezone(&zone));
        label = format!("{label} {start}–{end}");
    }
    let mut lines = fit_label_lines(&label, inner.width, inner.height);
    if run.clipped.bottom
        && lines.len() == usize::from(inner.height)
        && let Some(last) = lines.last_mut()
    {
        *last = truncate_display_width(last, usize::from(inner.width.saturating_sub(1)));
    }
    lines
}

/// Builds the label of an event box. A marker tells the state before the title: the selection
/// or a start above the view.
pub(super) fn run_label(title: &str, selected: bool, clipped_top: bool) -> String {
    let marker = if selected {
        "▶ "
    } else if clipped_top {
        "↑ "
    } else {
        ""
    };
    format!("{marker}{title}")
}
