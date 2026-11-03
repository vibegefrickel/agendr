//! The Day and Week grid: the all-day lanes, the timed grid, the rows, the days and the event
//! segments.

use super::{MINUTES_PER_DAY, TimelineItem, TimelineViewport, content_inner, item_for_day_in};
use crate::{
    app::{App, ClockZone, View},
    model::Event,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use ratatui::layout::{Constraint, Layout, Rect};

/// An event of this length or longer paints as a quiet background.
const BACKGROUND_EVENT_MINUTES: u16 = 6 * 60;

/// The possible minutes of one grid row, from the finest zoom to the coarsest.
const ROW_STEPS: [u16; 5] = [10, 15, 20, 30, 60];

/// The columns of the time label left of the day columns.
const TIME_LABEL_COLUMNS: u16 = 7;

/// The minimum columns of one day column.
const MIN_DAY_COLUMNS: u16 = 6;

/// The minimum inner rows: the day header, the separator and the grid rows.
const MIN_INNER_ROWS: u16 = 5;

/// The rows of the day header above the all-day lanes.
const DAY_HEADER_ROWS: u16 = 1;

#[derive(Debug, Clone, Copy)]
pub(crate) struct TimelineSegment {
    pub(crate) event_index: usize,
    pub(crate) start_minute: u16,
    pub(crate) end_minute: u16,
    pub(crate) rect: Rect,
    z_order: u8,
    pub(crate) is_long: bool,
    continues_from_above: bool,
    continues_below: bool,
}

/// Presentation-only coalescing of consecutive long-event segments.  The
/// source segments remain the authority for hit testing; a run only controls
/// how quietly a long duration is painted.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LongEventVisualRun {
    pub(crate) event_index: usize,
    pub(crate) rect: Rect,
    pub(crate) clipped_top: bool,
    pub(crate) clipped_bottom: bool,
}

/// The sole timed-event geometry authority for paint and hit testing.
///
/// A logical event can yield multiple vertical segments: every segment covers
/// one 30-minute display row with one active event set. This lets long events
/// reclaim width immediately when an overlap ends without overlapping another
/// segment inside the same terminal row.
pub(crate) fn timeline_segments(
    events: &[&Event],
    items: &[TimelineItem],
    cell: Rect,
    viewport: TimelineViewport,
) -> Vec<TimelineSegment> {
    let mut segments = Vec::new();
    for row in 0..viewport.rows {
        let row_start = viewport
            .start_minute
            .saturating_add(row.saturating_mul(viewport.minutes_per_row));
        let row_end = row_start
            .saturating_add(viewport.minutes_per_row)
            .min(viewport.end_minute());
        let mut backgrounds = items
            .iter()
            .copied()
            .filter(|item| item.start_minute < row_end && item.end_minute > row_start)
            .filter(|item| {
                item.end_minute.saturating_sub(item.start_minute) >= BACKGROUND_EVENT_MINUTES
            })
            .collect::<Vec<_>>();
        let mut foreground = items
            .iter()
            .copied()
            .filter(|item| item.start_minute < row_end && item.end_minute > row_start)
            .filter(|item| {
                item.end_minute.saturating_sub(item.start_minute) < BACKGROUND_EVENT_MINUTES
            })
            .collect::<Vec<_>>();
        if backgrounds.is_empty() && foreground.is_empty() {
            continue;
        }
        let stable_order = |left: &TimelineItem, right: &TimelineItem| {
            left.start_minute
                .cmp(&right.start_minute)
                .then_with(|| left.end_minute.cmp(&right.end_minute))
                .then_with(|| {
                    events[left.event_index]
                        .id
                        .cmp(&events[right.event_index].id)
                })
        };
        backgrounds.sort_by(stable_order);
        foreground.sort_by(stable_order);

        // This is deliberately row-local: two 15-minute changes inside one
        // 30-minute terminal row must use the same horizontal partition or
        // their distinct painted segments could overlap each other.
        // A short appointment gets the majority of the cell during a real
        // overlap. Without one, long events share all available width.
        let background_width = if foreground.is_empty() {
            cell.width
        } else if backgrounds.is_empty() {
            0
        } else {
            (cell.width / 3)
                .max(u16::try_from(backgrounds.len()).unwrap_or(u16::MAX))
                .min(cell.width.saturating_sub(1))
        };
        let segment_row = SegmentRow {
            cell,
            row,
            height: 1,
            start_minute: row_start,
            end_minute: row_end,
            first_visible_row: row == 0,
            last_visible_row: row + 1 == viewport.rows,
        };
        append_partitioned_segments(
            &mut segments,
            &backgrounds,
            segment_row,
            cell.x,
            background_width,
            0,
        );
        append_partitioned_segments(
            &mut segments,
            &foreground,
            segment_row,
            cell.x.saturating_add(background_width),
            cell.width.saturating_sub(background_width),
            1,
        );
    }
    // Painter and hit-test both consume this order. Foreground segments are
    // topmost when an intentionally overlapping terminal rectangle exists.
    segments.sort_by(|left, right| {
        left.z_order
            .cmp(&right.z_order)
            .then_with(|| left.start_minute.cmp(&right.start_minute))
            .then_with(|| left.event_index.cmp(&right.event_index))
    });
    segments
}

/// Joins the long-event segments of one event into runs, so that the painter draws one rail.
pub(crate) fn long_event_visual_runs(segments: &[TimelineSegment]) -> Vec<LongEventVisualRun> {
    let mut by_event = std::collections::BTreeMap::<usize, Vec<TimelineSegment>>::new();
    for segment in segments.iter().copied().filter(|segment| segment.is_long) {
        by_event
            .entry(segment.event_index)
            .or_default()
            .push(segment);
    }
    let mut runs = Vec::new();
    for (event_index, mut event_segments) in by_event {
        event_segments.sort_by_key(|segment| (segment.rect.y, segment.rect.x));
        let mut current = None::<LongEventVisualRun>;
        for segment in event_segments {
            if let Some(run) = current.as_mut()
                && run.rect.y.saturating_add(run.rect.height) == segment.rect.y
            {
                run.rect.height = run.rect.height.saturating_add(segment.rect.height);
                run.clipped_bottom = segment.continues_below;
            } else {
                if let Some(run) = current.take() {
                    runs.push(run);
                }
                current = Some(LongEventVisualRun {
                    event_index,
                    rect: segment.rect,
                    clipped_top: segment.continues_from_above,
                    clipped_bottom: segment.continues_below,
                });
            }
        }
        if let Some(run) = current {
            runs.push(run);
        }
    }
    runs.sort_by_key(|run| (run.rect.y, run.rect.x, run.event_index));
    runs
}

/// The rectangles in which one long-event run is painted. The renderer and the hit test read
/// the same value, so that a click selects only what the screen shows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LongEventPaint {
    pub(crate) run: LongEventVisualRun,
    /// The one-column rail of the Day view.
    pub(crate) rail: Option<Rect>,
    /// The one-row label. Only the first run of an event has one.
    pub(crate) label: Option<Rect>,
}

/// Places the rails and the labels of the long-event runs of one day cell.
///
/// The Day view gives each label its own row, so that two events with the same start do not
/// overwrite each other. `labeled` holds the events that already have a label on another day.
pub(crate) fn long_event_paints(
    runs: &[LongEventVisualRun],
    day_view: bool,
    cell: Rect,
    labeled: &mut std::collections::HashSet<usize>,
) -> Vec<LongEventPaint> {
    let rail_indices = runs
        .iter()
        .map(|run| run.event_index)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .enumerate()
        .map(|(index, event_index)| (event_index, u16::try_from(index).unwrap_or(u16::MAX)))
        .collect::<std::collections::BTreeMap<_, _>>();
    let rail_width = u16::try_from(rail_indices.len())
        .unwrap_or(u16::MAX)
        .min(cell.width);
    let label_x = cell.x.saturating_add(rail_width);
    let label_width = cell.x.saturating_add(cell.width).saturating_sub(label_x);
    let mut used_rows = std::collections::HashSet::new();
    runs.iter()
        .map(|run| {
            let first_run = labeled.insert(run.event_index);
            if !day_view {
                // A Week label is one row. A rail in every 30-minute row would be noise.
                let label = first_run.then(|| Rect::new(run.rect.x, run.rect.y, run.rect.width, 1));
                return LongEventPaint {
                    run: *run,
                    rail: None,
                    label,
                };
            }
            // Day rails have a stable home next to the time axis.
            let rail_index = rail_indices[&run.event_index].min(cell.width.saturating_sub(1));
            let rail = Rect::new(
                cell.x.saturating_add(rail_index),
                run.rect.y,
                1,
                run.rect.height,
            );
            let label = first_run
                .then(|| {
                    (run.rect.y..run.rect.y.saturating_add(run.rect.height))
                        .find(|row| used_rows.insert(*row))
                })
                .flatten()
                .map(|row| Rect::new(label_x, row, label_width, 1));
            LongEventPaint {
                run: *run,
                rail: Some(rail),
                label,
            }
        })
        .collect()
}

/// Lets the background and foreground layers share one description of the row.
#[derive(Debug, Clone, Copy)]
struct SegmentRow {
    cell: Rect,
    row: u16,
    height: u16,
    start_minute: u16,
    end_minute: u16,
    first_visible_row: bool,
    last_visible_row: bool,
}

/// Splits one layer of a row into equal columns, so that no two segments of a layer overlap.
fn append_partitioned_segments(
    output: &mut Vec<TimelineSegment>,
    items: &[TimelineItem],
    segment_row: SegmentRow,
    x: u16,
    width: u16,
    z_order: u8,
) {
    let SegmentRow {
        cell,
        row,
        height,
        start_minute,
        end_minute,
        first_visible_row,
        last_visible_row,
    } = segment_row;
    if items.is_empty() || width == 0 {
        return;
    }
    let columns = u16::try_from(items.len())
        .unwrap_or(u16::MAX)
        .min(width)
        .max(1);
    let column_width = (width / columns).max(1);
    for (column, item) in (0..columns).zip(items) {
        let left = x.saturating_add(column.saturating_mul(column_width));
        let right = if column + 1 == columns {
            x.saturating_add(width)
        } else {
            left.saturating_add(column_width)
        };
        output.push(TimelineSegment {
            event_index: item.event_index,
            start_minute,
            end_minute,
            rect: Rect::new(
                left,
                cell.y.saturating_add(row),
                right.saturating_sub(left).max(1),
                height.max(1),
            ),
            z_order,
            is_long: z_order == 0,
            continues_from_above: first_visible_row && item.start_minute < start_minute,
            continues_below: last_visible_row && item.end_minute > end_minute,
        });
    }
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

/// Returns the all-day lanes that fit while preserving a usable time grid,
/// plus the number that must be represented by an explicit overflow row.
/// This depends only on terminal geometry, never an arbitrary event limit.
fn all_day_lane_layout(total_lanes: usize, inner_height: u16) -> (u16, usize) {
    if total_lanes == 0 {
        return (0, 0);
    }
    // Header + separator + at least two timeline rows leave this many rows
    // for all-day content. Reserve the final available row for `+N more`.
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

/// Gives the days of the Day or the Week view, the only views with a timeline.
fn timeline_days(app: &App) -> Option<Vec<NaiveDate>> {
    match app.view {
        View::Day => Some(vec![app.active_date]),
        View::Week => {
            let first = app
                .view_range()
                .0
                .with_timezone(&app.clock.zone())
                .date_naive();
            Some(
                (0..7)
                    .map(|offset| first + Duration::days(offset))
                    .collect(),
            )
        }
        View::Month | View::Agenda => None,
    }
}

/// The Day and Week grid geometry that the drawing, the hit testing and the viewport sync share.
#[derive(Debug, Clone)]
pub(crate) struct TimelineLayout {
    /// The days of the columns, from left to right.
    pub(crate) days: Vec<NaiveDate>,
    /// The inner area of the view block.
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
}

impl TimelineLayout {
    /// Lays out the timeline of the Day or the Week view, if the view has a usable grid height.
    pub(crate) fn new(app: &App, content: Rect, events: &[&Event]) -> Option<Self> {
        let days = timeline_days(app)?;
        let zone = app.clock.zone();
        let inner = content_inner(content);
        if days.is_empty() || inner.height < MIN_INNER_ROWS {
            return None;
        }
        let all_day_events = days
            .iter()
            .map(|day| {
                events
                    .iter()
                    .enumerate()
                    .filter(|(_, event)| event.all_day && event.occurs_on_in(&zone, *day))
                    .map(|(index, _)| index)
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        let total_lanes = all_day_events.iter().map(Vec::len).max().unwrap_or(0);
        let (all_day_lanes, all_day_overflow) = all_day_lane_layout(total_lanes, inner.height);
        let all_day_rows = if all_day_lanes > 0 {
            all_day_lanes + u16::from(all_day_overflow > 0) + 1
        } else if all_day_overflow > 0 {
            2
        } else {
            0
        };
        let grid_y = inner.y + DAY_HEADER_ROWS + all_day_rows;
        // With `MIN_INNER_ROWS`, `all_day_lane_layout` always leaves two grid rows.
        let grid_height = inner.height.saturating_sub(DAY_HEADER_ROWS + all_day_rows);
        if grid_height < 2 {
            return None;
        }
        let day_count = u32::try_from(days.len()).unwrap_or(u32::MAX);
        let columns = Layout::horizontal(
            [
                vec![Constraint::Length(TIME_LABEL_COLUMNS)],
                vec![Constraint::Ratio(1, day_count); days.len()],
            ]
            .concat(),
        )
        .split(inner)
        .to_vec();
        Some(Self {
            days,
            inner,
            columns,
            all_day_events,
            all_day_lanes,
            all_day_overflow,
            all_day_rows,
            grid_y,
            zone,
            viewport: timeline_viewport(
                app.timeline_start_minute,
                grid_height,
                app.config.timeline.window_minutes(),
            ),
        })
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

    /// Gives the visible timed rows of one day, where its segments and its today band go.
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

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn a_timed_range_maps_to_the_grid_rows_of_its_day() {
        let mut app = crate::ui::test_support::dense_day_app(0, false).await;
        app.view = View::Week;
        app.timeline_start_minute = 8 * 60;
        // 33 rows give a grid of 32 half-hour rows: 08:00 to midnight without spare rows.
        let layout = TimelineLayout::new(&app, Rect::new(0, 3, 120, 33), &[]).unwrap();
        let day = layout.days[1];
        let at = |time| crate::ui::test_support::fixture_local_time(day, time);
        let rects = layout.range_rects(at("15:00"), at("16:00"));
        let cell = layout.day_cell(1);
        assert_eq!(rects, [Rect::new(cell.x, cell.y + 14, cell.width, 2)]);
        assert!(layout.range_rects(at("01:00"), at("02:00")).is_empty());
    }

    #[test]
    fn the_viewport_aligns_to_the_row_step_and_stops_at_midnight() {
        let viewport = timeline_viewport(8 * 60 + 15, 26, 13 * 60);
        assert_eq!(viewport.start_minute, 8 * 60);
        assert_eq!(viewport.minutes_per_row, 30);
        assert_eq!(viewport.rows, 26);
        assert_eq!(timeline_viewport(0, 10, 13 * 60).rows, 10);
    }

    #[test]
    fn the_grid_starts_earlier_when_midnight_leaves_spare_rows() {
        // 08:00 to midnight is 32 half-hour rows. A 35-row grid starts at 06:30 instead.
        let viewport = timeline_viewport(8 * 60, 35, 13 * 60);
        assert_eq!(viewport.start_minute, 6 * 60 + 30);
        assert_eq!(viewport.rows, 35);
        // A scroll to the end stops where midnight is the last row.
        let end = timeline_viewport(22 * 60, 26, 13 * 60);
        assert_eq!(end.start_minute, 11 * 60);
        assert_eq!(end.rows, 26);
        // A grid taller than the day starts at midnight and shows the whole day.
        let tall = timeline_viewport(8 * 60, 200, 13 * 60);
        assert_eq!(tall.minutes_per_row, 10);
        assert_eq!(tall.start_minute, 0);
        assert_eq!(tall.rows, 144);
    }

    #[test]
    fn the_row_step_zooms_in_until_the_window_fits_the_grid() {
        // 13 hours in 10 rows do not fit: the coarsest step stays, and the day scrolls.
        assert_eq!(timeline_viewport(0, 10, 13 * 60).minutes_per_row, 60);
        assert_eq!(timeline_viewport(0, 26, 13 * 60).minutes_per_row, 30);
        assert_eq!(timeline_viewport(0, 40, 13 * 60).minutes_per_row, 20);
        assert_eq!(timeline_viewport(0, 60, 13 * 60).minutes_per_row, 15);
        assert_eq!(timeline_viewport(0, 80, 13 * 60).minutes_per_row, 10);
        // The start snaps to the step of the zoom.
        assert_eq!(
            timeline_viewport(8 * 60 + 15, 40, 13 * 60).start_minute,
            8 * 60
        );
        assert_eq!(
            timeline_viewport(8 * 60 + 15, 80, 13 * 60).start_minute,
            8 * 60 + 10
        );
    }

    #[test]
    fn all_day_lanes_keep_two_grid_rows_and_report_the_overflow() {
        assert_eq!(all_day_lane_layout(0, 20), (0, 0));
        assert_eq!(all_day_lane_layout(3, 20), (3, 0));
        assert_eq!(all_day_lane_layout(8, 10), (5, 3));
        assert_eq!(all_day_lane_layout(4, 5), (0, 4));
    }
}
