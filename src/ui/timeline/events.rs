use crate::{
    app::{App, ClockZone},
    layout::{
        TimelineLayout, TimelineRun, raise_selected, timed_items, timeline_runs, timeline_segments,
    },
    model::Event,
    ui::{
        calendar_colors::CalendarColors,
        text::{display_width, fit_label_lines, time_text, truncate_display_width},
        theme::{event_style, palette},
    },
};
use chrono::{DateTime, Timelike};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph},
};
use std::collections::BTreeMap;

/// The glyphs of the left and the right edge of an event box: one eighth of a cell. The edge
/// shows the terminal background, so that two boxes side by side keep a thin gap of a quarter
/// cell between them.
const LEFT_EDGE: &str = "▏";
const RIGHT_EDGE: &str = "▕";
/// The edges of a selected box: half a cell, so that the selection stands out.
const SELECTED_LEFT_EDGE: &str = "▌";
const SELECTED_RIGHT_EDGE: &str = "▐";

/// Paints the timed events per day, because each day column has its own segment layout.
pub(super) fn draw_timeline_events(
    frame: &mut Frame<'_>,
    app: &App,
    events: &[&Event],
    colors: &CalendarColors,
    layout: &TimelineLayout,
) {
    let mut day_items = Vec::new();
    for day in &layout.days {
        day_items.push(timed_items(app.clock.zone(), events, *day));
    }
    // While a timed box of this grid is selected, only that box shows the times and the details.
    // The flag reads the items, not the runs, so that a scroll does not change it.
    let selection = day_items
        .iter()
        .flatten()
        .any(|item| item.event_index == app.selected_event);
    let day_runs = day_items.iter().enumerate().map(|(day_index, items)| {
        let cell = layout.day_cell(day_index);
        let segments = timeline_segments(events, items, cell, layout.viewport);
        raise_selected(timeline_runs(&segments), app.selected_event, cell)
    });
    for runs in day_runs {
        // The runs of one event come from the top down, so each run goes on with the label.
        let mut flows = BTreeMap::new();
        for run in runs {
            let event = events[run.event_index];
            let details = !selection || run.event_index == app.selected_event;
            let flow = flows
                .entry(run.event_index)
                .or_insert_with(|| LabelFlow::new(app, event, details));
            draw_run(frame, app, &run, colors.of_event(event), flow);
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
/// an event holds its title, and each run shows the next rows of the label flow. The long runs
/// come first, so that a short event stays on top.
fn draw_run(
    frame: &mut Frame<'_>,
    app: &App,
    run: &TimelineRun,
    color: Color,
    flow: &mut LabelFlow<'_>,
) {
    let selected = run.event_index == app.selected_event;
    let style = event_style(color, selected);
    // A Paragraph writes only its glyphs, and a Block fill sets only the style. The clear removes
    // the glyphs below the box: the grid, the now lines and an earlier event.
    frame.render_widget(Clear, run.rect);
    frame.render_widget(Block::default().style(style), run.rect);
    draw_edges(frame, run.rect, style, selected);
    let inner = box_inner(run.rect);
    let bold = style.add_modifier(Modifier::BOLD);
    let plain = style.remove_modifier(Modifier::BOLD);
    let lines = flow
        .rows(run, selected, inner)
        .into_iter()
        .map(|row| {
            Line::from(vec![
                Span::styled(row.bold, bold),
                Span::styled(row.plain, plain),
            ])
        })
        .collect::<Vec<_>>();
    if !lines.is_empty() {
        frame.render_widget(Paragraph::new(lines).style(style), inner);
    }
    if run.clipped.bottom && inner.width > 0 && inner.height > 0 {
        frame.render_widget(
            Paragraph::new("↓").style(style),
            Rect::new(inner.x + inner.width - 1, inner.y + inner.height - 1, 1, 1),
        );
    }
}

/// Paints the edge glyphs of a box in the style of the box, so that the edges show the
/// terminal background. A selected box gets the wide edges. A one-column box has only the left
/// edge.
fn draw_edges(frame: &mut Frame<'_>, rect: Rect, style: Style, selected: bool) {
    if rect.width == 0 {
        return;
    }
    let (left, right) = if selected {
        (SELECTED_LEFT_EDGE, SELECTED_RIGHT_EDGE)
    } else {
        (LEFT_EDGE, RIGHT_EDGE)
    };
    draw_edge_column(frame, rect.x, rect, left, style);
    if rect.width > 1 {
        draw_edge_column(frame, rect.right() - 1, rect, right, style);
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

/// One row of a box label: a bold part (the title), then a plain part (the times or a detail).
#[derive(Debug, PartialEq, Eq)]
pub(super) struct LabelRow {
    pub(super) bold: String,
    pub(super) plain: String,
}

impl LabelRow {
    /// Gives a row with only a plain part.
    fn plain(text: String) -> Self {
        Self {
            bold: String::new(),
            plain: text,
        }
    }

    /// Cuts the row to `width` columns. The bold part keeps its columns first.
    fn cut_to(&mut self, width: usize) {
        let bold = display_width(&self.bold);
        if bold >= width {
            self.bold = truncate_display_width(&self.bold, width);
            self.plain.clear();
        } else {
            self.plain = truncate_display_width(&self.plain, width - bold);
        }
    }
}

/// The label of one event, shared by its runs. The first run shows the title in bold, then the
/// start and the end time. The times stay on the last title row when they fit there. Each run
/// fills its free rows with the times and the details that the runs above it did not show. When
/// an overlap splits a box into runs, the label goes on in the next run.
pub(super) struct LabelFlow<'a> {
    event: &'a Event,
    times: Option<String>,
    details: Vec<&'a str>,
    details_shown: usize,
}

impl<'a> LabelFlow<'a> {
    /// Collects the times and the details of `event`. Without `details`, the label is only the
    /// title.
    pub(super) fn new(app: &App, event: &'a Event, details: bool) -> Self {
        let zone = app.clock.zone();
        let times = format!(
            "{}–{}",
            time_text(app, &event.start.with_timezone(&zone)),
            time_text(app, &event.end.with_timezone(&zone))
        );
        Self {
            event,
            times: details.then_some(times),
            details: if details {
                event_details(event).collect()
            } else {
                Vec::new()
            },
            details_shown: 0,
        }
    }

    /// Gives the rows of `run` and marks them as shown. The last row keeps a column free for the
    /// `↓` cue of a run that continues below the view.
    pub(super) fn rows(&mut self, run: &TimelineRun, selected: bool, inner: Rect) -> Vec<LabelRow> {
        let (width, height) = (usize::from(inner.width), usize::from(inner.height));
        if width == 0 || height == 0 {
            return Vec::new();
        }
        let mut rows = if run.labeled {
            self.title_rows(run, selected, inner)
        } else {
            Vec::new()
        };
        if rows.len() < height
            && let Some(times) = self.times.take()
        {
            rows.push(LabelRow::plain(truncate_display_width(&times, width)));
        }
        let free = height.saturating_sub(rows.len());
        let next = self.details.iter().skip(self.details_shown).take(free);
        let before = rows.len();
        rows.extend(next.map(|detail| LabelRow::plain(truncate_display_width(detail, width))));
        self.details_shown += rows.len() - before;
        if run.clipped.bottom
            && rows.len() == height
            && let Some(last) = rows.last_mut()
        {
            last.cut_to(width - 1);
        }
        rows
    }

    /// Wraps the title into the box in bold and puts the times on its last row when they fit.
    fn title_rows(&mut self, run: &TimelineRun, selected: bool, inner: Rect) -> Vec<LabelRow> {
        let title = run_label(self.event.display_title(), selected, run.clipped.top);
        let mut rows = fit_label_lines(&title, inner.width, inner.height)
            .into_iter()
            .map(|bold| LabelRow {
                bold,
                plain: String::new(),
            })
            .collect::<Vec<_>>();
        if let (Some(last), Some(times)) = (rows.last_mut(), &self.times)
            && display_width(&last.bold) + 1 + display_width(times) <= usize::from(inner.width)
        {
            last.plain = format!(" {times}");
            self.times = None;
        }
        rows
    }
}

/// Gives the details of an event box: the lines of the location, then the lines of the notes,
/// without blank lines. The Details popup shows the rest.
fn event_details(event: &Event) -> impl Iterator<Item = &str> {
    let notes = event
        .notes
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty());
    event.location_lines().chain(notes)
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
