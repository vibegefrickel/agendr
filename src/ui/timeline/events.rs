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
    text::Line,
    widgets::{Block, Clear, Paragraph},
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
    for (day_index, day) in layout.days.iter().enumerate() {
        let cell = layout.day_cell(day_index);
        let items = timed_items(app.clock.zone(), events, *day);
        let segments = timeline_segments(events, &items, cell, layout.viewport);
        for run in timeline_runs(&segments) {
            let event = events[run.event_index];
            draw_run(frame, app, event, &run, colors.of_event(event));
        }
    }
}

/// Paints a thin line on the row of the current time in the days other than today, when the
/// grid shows today, so that the eye finds the row first and then the column. The events cover
/// the thin lines.
pub(super) fn draw_thin_now_lines(frame: &mut Frame<'_>, app: &App, layout: &TimelineLayout) {
    let Some((today_index, row)) = today_now_row(app, layout) else {
        return;
    };
    let style = Style::default().fg(palette().today);
    for day_index in (0..layout.days.len()).filter(|index| *index != today_index) {
        let cell = layout.day_cell(day_index);
        frame.render_widget(
            Paragraph::new("┈".repeat(usize::from(cell.width))).style(style),
            Rect::new(cell.x, cell.y + row, cell.width, 1),
        );
    }
}

/// Paints the line of the current time through the full column of today, with `NOW` in its
/// middle. It comes after the events, so that it stays visible on a busy day.
pub(super) fn draw_today_now_line(frame: &mut Frame<'_>, app: &App, layout: &TimelineLayout) {
    let Some((today_index, row)) = today_now_row(app, layout) else {
        return;
    };
    let cell = layout.day_cell(today_index);
    // The line replaces the reversed colors of an event box with its own.
    let style = Style::default()
        .fg(palette().today)
        .bg(palette().today_shade)
        .add_modifier(Modifier::BOLD)
        .remove_modifier(Modifier::REVERSED);
    frame.render_widget(
        Paragraph::new(today_now_text(cell.width)).style(style),
        Rect::new(cell.x, cell.y + row, cell.width, 1),
    );
}

/// Gives the text of the today now line: `NOW` in the middle of a fat line. A column too narrow
/// for the word gets only the line.
pub(super) fn today_now_text(width: u16) -> String {
    const LABEL: &str = " NOW ";
    let width = usize::from(width);
    let Some(rest) = width.checked_sub(LABEL.len()).filter(|rest| *rest >= 2) else {
        return "━".repeat(width);
    };
    let left = rest / 2;
    format!("{}{LABEL}{}", "━".repeat(left), "━".repeat(rest - left))
}

/// Gives the column of today and the grid row of the current time, if the grid shows both.
fn today_now_row(app: &App, layout: &TimelineLayout) -> Option<(usize, u16)> {
    let now = app.clock.zoned_now();
    let today_index = layout
        .days
        .iter()
        .position(|day| *day == now.date_naive())?;
    now_row(&now, layout).map(|row| (today_index, row))
}

/// Gives the grid row of the current time, if the viewport shows it.
fn now_row(now: &DateTime<ClockZone>, layout: &TimelineLayout) -> Option<u16> {
    let minute = u16::try_from(now.hour() * 60 + now.minute()).unwrap_or(u16::MAX);
    layout.viewport.row_for(minute)
}

/// Paints one run as a box in the calendar color with an edge on each side. The first run of
/// an event holds its title, wrapped into the rows between the edges. The long runs come first,
/// so that a short event stays on top.
fn draw_run(frame: &mut Frame<'_>, app: &App, event: &Event, run: &TimelineRun, color: Color) {
    let selected = run.event_index == app.selected_event;
    let style = event_style(color, selected);
    // A Paragraph writes only its glyphs, and a Block fill sets only the style. The clear removes
    // the glyphs below the box: the grid, the now lines and an earlier event.
    frame.render_widget(Clear, run.rect);
    frame.render_widget(Block::default().style(style), run.rect);
    draw_edges(frame, run.rect, event_edge_style(color, selected));
    let inner = box_inner(run.rect);
    if run.labeled {
        let label = run_label_lines(app, event, run, selected, inner);
        let title = style.add_modifier(Modifier::BOLD);
        let details = style.remove_modifier(Modifier::BOLD);
        let lines = label
            .lines
            .into_iter()
            .enumerate()
            .map(|(row, text)| {
                Line::styled(
                    text,
                    if row < label.title_rows {
                        title
                    } else {
                        details
                    },
                )
            })
            .collect::<Vec<_>>();
        frame.render_widget(Paragraph::new(lines).style(style), inner);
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

/// The rows of a box label: the title rows in bold, then a blank row and the details.
pub(super) struct RunLabel {
    pub(super) lines: Vec<String>,
    pub(super) title_rows: usize,
}

/// Builds the rows of a label. When the box has room after the title and a blank row, the
/// details follow: the time, the lines of the location and the lines of the notes, as many as
/// fit. The last row keeps a column free for the `↓` cue of a run that continues below the view.
pub(super) fn run_label_lines(
    app: &App,
    event: &Event,
    run: &TimelineRun,
    selected: bool,
    inner: Rect,
) -> RunLabel {
    let title = run_label(event.display_title(), selected, run.clipped.top);
    let mut lines = fit_label_lines(&title, inner.width, inner.height);
    let title_rows = lines.len();
    let free = usize::from(inner.height).saturating_sub(title_rows + 1);
    if title_rows > 0 && free > 0 {
        lines.push(String::new());
        lines.extend(
            event_details(app, event)
                .take(free)
                .map(|detail| truncate_display_width(&detail, usize::from(inner.width))),
        );
    }
    if run.clipped.bottom
        && lines.len() == usize::from(inner.height)
        && let Some(last) = lines.last_mut()
    {
        *last = truncate_display_width(last, usize::from(inner.width.saturating_sub(1)));
    }
    RunLabel { lines, title_rows }
}

/// Gives the details of an event box, from the most to the least useful: the time range, the
/// lines of the location and the lines of the notes without blank lines.
fn event_details<'a>(app: &App, event: &'a Event) -> impl Iterator<Item = String> + 'a {
    let zone = app.clock.zone();
    let time = format!(
        "{}–{}",
        time_text(app, &event.start.with_timezone(&zone)),
        time_text(app, &event.end.with_timezone(&zone))
    );
    let notes = event
        .notes
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    std::iter::once(time).chain(event.location_lines().chain(notes).map(str::to_owned))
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
