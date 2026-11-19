//! The time grids of the day levels and the Fortnight: the all-day lanes, the timed grid, the
//! rows, the days and the event segments.

mod runs;
mod segments;
#[cfg(test)]
mod tests;

#[cfg(test)]
pub(crate) use runs::RunClip;
pub(crate) use runs::TimelineRun;
#[cfg(test)]
pub(crate) use runs::timeline_runs;
#[cfg(test)]
pub(crate) use segments::{TimelineSegment, timeline_segments};

use super::{MINUTES_PER_DAY, TimelineItem, TimelineViewport, content_inner, item_for_day_in};
use crate::{
    app::{App, ClockZone, Zoom},
    model::Event,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use ratatui::layout::{Constraint, Layout, Rect};

/// The possible minutes of one grid row, from the finest zoom to the coarsest.
const ROW_STEPS: [u16; 5] = [10, 15, 20, 30, 60];

/// The columns of the time label left of the day columns.
pub(crate) const TIME_LABEL_COLUMNS: u16 = 7;

/// The minimum columns of one day column.
pub(crate) const MIN_DAY_COLUMNS: u16 = 6;

/// The minimum inner rows: the day header, the separator and the grid rows.
const MIN_INNER_ROWS: u16 = 5;

/// The rows of the day header above the all-day lanes.
const DAY_HEADER_ROWS: u16 = 1;

/// The rows between two stacked time grids. The renderer paints a muted rule there.
const GRID_GAP_ROWS: u16 = 1;

/// Splits a grid area into the time label column and one column for each day.
fn day_columns(inner: Rect, day_count: usize) -> Vec<Rect> {
    let ratio = u32::try_from(day_count).unwrap_or(u32::MAX);
    Layout::horizontal(
        [
            vec![Constraint::Length(TIME_LABEL_COLUMNS)],
            vec![Constraint::Ratio(1, ratio); day_count],
        ]
        .concat(),
    )
    .split(inner)
    .to_vec()
}

/// Zooms the grid so that the configured window fits the grid height, aligned to the row step.
fn timeline_viewport(
    timeline_start_minute: u16,
    grid_height: u16,
    window_minutes: u16,
) -> TimelineViewport {
    // The finest step whose rows for the window fit. A compact terminal keeps 60-minute rows
    // and scrolls through the rest of the day.
    let minutes_per_row = ROW_STEPS
        .into_iter()
        .find(|step| window_minutes.div_ceil(*step) <= grid_height)
        .unwrap_or(60);
    let start_minute = (timeline_start_minute / minutes_per_row) * minutes_per_row;
    // When the rows up to midnight leave spare rows, the grid starts earlier and fills them.
    let rows_to_midnight = MINUTES_PER_DAY.saturating_sub(start_minute) / minutes_per_row;
    let start_minute = if rows_to_midnight < grid_height {
        let latest_start =
            MINUTES_PER_DAY.saturating_sub(grid_height.saturating_mul(minutes_per_row));
        (latest_start / minutes_per_row) * minutes_per_row
    } else {
        start_minute
    };
    TimelineViewport {
        start_minute,
        minutes_per_row,
        rows: grid_height.min((MINUTES_PER_DAY.saturating_sub(start_minute)) / minutes_per_row),
    }
}

/// Gives the all-day lanes that fit and keep a usable time grid. It also gives the number of
/// events that the `+N more` row stands for. Only the terminal height decides both.
fn all_day_lane_layout(total_lanes: usize, inner_height: u16) -> (u16, usize) {
    if total_lanes == 0 {
        return (0, 0);
    }
    // The header, the separator and two grid rows stay. The rest is for the all-day content.
    // The last of these rows holds `+N more`.
    let capacity = usize::from(inner_height.saturating_sub(4));
    if total_lanes <= capacity {
        (u16::try_from(total_lanes).unwrap_or(u16::MAX), 0)
    } else {
        let displayed = capacity.saturating_sub(1);
        (
            u16::try_from(displayed).unwrap_or(u16::MAX),
            total_lanes.saturating_sub(displayed),
        )
    }
}

/// Clips the timed events to one day, so that the painter and the hit testing get the same items.
pub(crate) fn timed_items(zone: ClockZone, events: &[&Event], day: NaiveDate) -> Vec<TimelineItem> {
    events
        .iter()
        .enumerate()
        .filter(|(_, event)| !event.all_day)
        .filter_map(|(event_index, event)| {
            item_for_day_in(&zone, event_index, event.start, event.end, false, day)
        })
        .collect()
}

/// Gives the days of each time grid, from top to bottom. A day level has `n` days from the
/// active date. The Fortnight has the two weeks of the shown Fortnight. The other levels have no
/// time grid.
fn timeline_grid_days(app: &App) -> Option<Vec<Vec<NaiveDate>>> {
    let (start, grids, count) = match app.zoom {
        Zoom::Days(count) => (app.active_date, 1, i64::from(count.max(1))),
        Zoom::Fortnight => (app.shown_fortnight_start(), 2, 7),
        Zoom::Agenda | Zoom::Month | Zoom::Year | Zoom::Years => return None,
    };
    Some(
        (0..grids)
            .map(|grid| {
                (0..count)
                    .map(|offset| start + Duration::days(grid * count + offset))
                    .collect()
            })
            .collect(),
    )
}

/// Splits the inner area into `count` grid areas of the same height, `GRID_GAP_ROWS` apart, so
/// that all grids get the same rows. A spare row stays below the last grid.
fn grid_areas(inner: Rect, count: usize) -> Vec<Rect> {
    let count = u16::try_from(count.max(1)).unwrap_or(u16::MAX);
    let gaps = (count - 1).saturating_mul(GRID_GAP_ROWS);
    let height = inner.height.saturating_sub(gaps) / count;
    (0..count)
        .map(|grid| {
            let y = inner
                .y
                .saturating_add(grid.saturating_mul(height.saturating_add(GRID_GAP_ROWS)));
            Rect::new(inner.x, y, inner.width, height)
        })
        .collect()
}

/// Gives the indices of the all-day events of one day in `visible_events()` order.
fn all_day_event_indices(zone: ClockZone, events: &[&Event], day: NaiveDate) -> Vec<usize> {
    events
        .iter()
        .enumerate()
        .filter(|(_, event)| event.all_day && event.occurs_on_in(&zone, day))
        .map(|(index, _)| index)
        .collect()
}

/// The time grid geometry that the drawing, the hit testing and the viewport sync share.
#[derive(Debug, Clone)]
pub(crate) struct TimelineLayout {
    /// The days of the columns, from left to right.
    pub(crate) days: Vec<NaiveDate>,
    /// The area of this grid in the view block. A Fortnight grid gets one half.
    pub(crate) inner: Rect,
    /// The time label column, then one column for each day.
    columns: Vec<Rect>,
    /// For each day, the indices of its all-day events in `visible_events()` order.
    all_day_events: Vec<Vec<usize>>,
    /// The all-day lanes that show events.
    pub(crate) all_day_lanes: u16,
    /// The all-day events that do not fit into the lanes.
    pub(crate) all_day_overflow: usize,
    /// The rows of the all-day block: the lanes, the overflow row and the separator.
    pub(crate) all_day_rows: u16,
    /// The first row of the timed grid.
    pub(crate) grid_y: u16,
    /// The minute window of the timed grid.
    pub(crate) viewport: TimelineViewport,
    /// The zone of the app clock. It clips the timed events to the days.
    pub(crate) zone: ClockZone,
    /// For each day, the painted runs of its timed events.
    day_runs: Vec<Vec<TimelineRun>>,
    /// Tells whether a timed event of this grid is the selected event.
    shows_timed_selection: bool,
}

impl TimelineLayout {
    /// If the zoom has a usable grid height, lays out the first time grid of the level. The app
    /// reads its grids from `FrameView`. Only the tests lay out one grid alone.
    #[cfg(test)]
    pub(crate) fn new(app: &App, content: Rect, events: &[&Event]) -> Option<Self> {
        Self::grids(app, content, events)?.into_iter().next()
    }

    /// Lays out the time grids of the level from top to bottom. All grids share the all-day
    /// lanes and the viewport, so that one scroll moves the same rows in each grid.
    pub(crate) fn grids(app: &App, content: Rect, events: &[&Event]) -> Option<Vec<Self>> {
        #[cfg(test)]
        crate::app::count_work(crate::app::FrameWork::TimelineLayout);
        let grid_days = timeline_grid_days(app)?;
        let zone = app.clock.zone();
        let areas = grid_areas(content_inner(content), grid_days.len());
        let height = areas.first()?.height;
        if height < MIN_INNER_ROWS {
            return None;
        }
        let all_day_events = grid_days
            .iter()
            .map(|days| {
                days.iter()
                    .map(|day| all_day_event_indices(zone, events, *day))
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let total_lanes = all_day_events
            .iter()
            .flatten()
            .map(Vec::len)
            .max()
            .unwrap_or(0);
        let (all_day_lanes, all_day_overflow) = all_day_lane_layout(total_lanes, height);
        let all_day_rows = if all_day_lanes > 0 {
            all_day_lanes + u16::from(all_day_overflow > 0) + 1
        } else if all_day_overflow > 0 {
            2
        } else {
            0
        };
        // With `MIN_INNER_ROWS`, `all_day_lane_layout` always leaves two grid rows.
        let grid_height = height.saturating_sub(DAY_HEADER_ROWS + all_day_rows);
        if grid_height < 2 {
            return None;
        }
        let viewport = timeline_viewport(
            app.timeline_start_minute,
            grid_height,
            app.config.timeline.window_minutes(),
        );
        Some(
            grid_days
                .into_iter()
                .zip(all_day_events)
                .zip(areas)
                .map(|((days, all_day_events), inner)| Self {
                    columns: day_columns(inner, days.len()),
                    days,
                    inner,
                    all_day_events,
                    all_day_lanes,
                    all_day_overflow,
                    all_day_rows,
                    grid_y: inner.y + DAY_HEADER_ROWS + all_day_rows,
                    viewport,
                    zone,
                    day_runs: Vec::new(),
                    shows_timed_selection: false,
                })
                // A grid that does not fit shows the empty state and has no hit geometry.
                .map(|layout| {
                    if layout.fits_width() {
                        layout.with_runs(events, app.selected_event)
                    } else {
                        layout
                    }
                })
                .collect(),
        )
    }

    /// Tells whether every day column gets its minimum width next to the time label.
    pub(crate) fn fits_width(&self) -> bool {
        let day_count = u16::try_from(self.days.len()).unwrap_or(u16::MAX);
        self.inner.width
            >= day_count
                .saturating_mul(MIN_DAY_COLUMNS)
                .saturating_add(TIME_LABEL_COLUMNS)
    }

    /// Gives the column of the time labels.
    pub(crate) fn label_column(&self) -> Rect {
        self.columns[0]
    }

    /// Gives the full column of one day, from the top to the bottom of the inner area.
    pub(crate) fn day_column(&self, day_index: usize) -> Rect {
        self.columns[day_index + 1]
    }

    /// Gives the columns of all days, from left to right.
    pub(crate) fn day_columns(&self) -> &[Rect] {
        &self.columns[1..]
    }

    /// Gives the header row of one day.
    pub(crate) fn day_header(&self, day_index: usize) -> Rect {
        let column = self.day_column(day_index);
        Rect::new(column.x, self.inner.y, column.width, 1)
    }

    /// Gives the visible timed rows of one day, where its segments and the now line go.
    pub(crate) fn day_cell(&self, day_index: usize) -> Rect {
        let column = self.day_column(day_index);
        Rect::new(column.x, self.grid_y, column.width, self.viewport.rows)
    }

    /// Gives the first row of the all-day block.
    pub(crate) fn all_day_y(&self) -> u16 {
        self.inner.y + DAY_HEADER_ROWS
    }

    /// Gives one all-day lane of one day.
    pub(crate) fn all_day_lane(&self, day_index: usize, lane: u16) -> Rect {
        let column = self.day_column(day_index);
        Rect::new(column.x, self.all_day_y() + lane, column.width, 1)
    }

    /// Gives the `+N more` row of one day below the all-day lanes.
    pub(crate) fn all_day_overflow_row(&self, day_index: usize) -> Rect {
        self.all_day_lane(day_index, self.all_day_lanes)
    }

    /// Gives the all-day event in one lane of one day as an index into `visible_events()`.
    pub(crate) fn all_day_event(&self, day_index: usize, lane: u16) -> Option<usize> {
        self.all_day_events
            .get(day_index)?
            .get(usize::from(lane))
            .copied()
    }

    /// Counts the all-day events of one day that do not fit into the lanes.
    pub(crate) fn hidden_all_day_events(&self, day_index: usize) -> usize {
        self.all_day_events.get(day_index).map_or(0, |events| {
            events.len().saturating_sub(usize::from(self.all_day_lanes))
        })
    }

    /// Gives the grid rows of a timed range in each shown day, so that a drag ghost lines up.
    pub(crate) fn range_rects(&self, start: DateTime<Utc>, end: DateTime<Utc>) -> Vec<Rect> {
        self.days
            .iter()
            .enumerate()
            .filter_map(|(day_index, day)| {
                let item = item_for_day_in(&self.zone, 0, start, end, false, *day)?;
                let (row, rows) = self
                    .viewport
                    .rows_for_range(item.start_minute, item.end_minute)?;
                let cell = self.day_cell(day_index);
                Some(Rect::new(cell.x, cell.y + row, cell.width, rows))
            })
            .collect()
    }

    /// Gives the first all-day lane of each shown day in a date range, so that an all-day drag
    /// ghost covers the rows that answer the drop.
    pub(crate) fn all_day_range_rects(
        &self,
        start_date: NaiveDate,
        end_date_exclusive: NaiveDate,
    ) -> Vec<Rect> {
        if self.all_day_lanes == 0 {
            return Vec::new();
        }
        self.days
            .iter()
            .enumerate()
            .filter(|(_, day)| (start_date..end_date_exclusive).contains(*day))
            .map(|(day_index, _)| self.all_day_lane(day_index, 0))
            .collect()
    }

    /// Gives the span from the first to the last day column with the given rows.
    pub(crate) fn day_span(&self, y: u16, height: u16) -> Rect {
        let first = self.day_column(0);
        let last = self.day_column(self.days.len() - 1);
        Rect::new(
            first.x,
            y,
            last.x.saturating_add(last.width).saturating_sub(first.x),
            height,
        )
    }
}
