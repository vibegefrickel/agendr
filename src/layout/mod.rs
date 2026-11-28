//! Pure calendar geometry for the renderer, the mouse hit testing and the viewport sync.
//!
//! This module draws nothing. The root holds the minute geometry of a day without Ratatui
//! types. That keeps overlap and clipping deterministic, cheap to test, and independent of a
//! terminal's current size. The submodules use the Ratatui `Rect` only as a value:
//!
//! - `frame` splits the screen into the body, the status bar and the omnibox. It also holds
//!   the title row and the even block spread that the Year and the Years share.
//! - `timeline` lays out the time grid of the day levels and its event segments.
//! - `month` lays out the day grid of the Fortnight and the Month level, and the cell budget.
//! - `year` lays out the twelve months of the Year level and gives its mouse targets.
//! - `years` lays out the year grid of the Years level and gives its mouse targets.
//! - `agenda` gives the rows of the agenda list.
//! - `calendar_manager` splits the Calendar Manager into its two panes and gives the list rows.
//! - `hit_geometry` builds the mouse targets from these layouts.

mod agenda;
mod calendar_manager;
mod frame;
mod hit_geometry;
mod month;
mod timeline;
mod year;
mod years;

#[cfg(test)]
pub(crate) use agenda::agenda_event_rows;
pub(crate) use agenda::{AgendaRow, AgendaRows};
pub(crate) use calendar_manager::{CalendarListLine, CalendarManagerLayout};
pub(crate) use frame::{FrameLayout, content_inner};
pub use hit_geometry::{calendar_hit_geometry, calendar_hit_geometry_of};
#[cfg(test)]
pub(crate) use month::day_grid_layout;
pub(crate) use month::{DayGridLayout, MonthCellLayout, MonthGrid, month_row_budget};
#[cfg(test)]
pub(crate) use timeline::RunClip;
pub(crate) use timeline::{MIN_DAY_COLUMNS, TIME_LABEL_COLUMNS};
pub(crate) use timeline::{TimelineLayout, TimelineRun};
#[cfg(test)]
pub(crate) use timeline::{TimelineSegment, timed_items, timeline_runs, timeline_segments};
pub(crate) use year::{
    YEAR_GRID_SIZE, YearDayCell, YearLayout, YearMonthBlock, year_layout, year_layout_for,
};
pub(crate) use years::{
    FIRST_YEAR, LAST_YEAR, YEARS_GRID_SIZE, YearsLayout, date_in_year, years_layout,
};

use crate::model::{instant, local_time};
use jiff::{
    Timestamp, ToSpan as _,
    civil::{Date, Time},
    tz::TimeZone,
};
use tuilibr::cells::to_u16;

/// The number of minutes in one day.
pub const MINUTES_PER_DAY: u16 = 24 * 60;

/// One timed event that the time grid places in a day column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimelineItem {
    /// The index of the event in the visible events.
    pub event_index: usize,
    /// The start in minutes after the local midnight.
    pub start_minute: u16,
    /// The end in minutes after the local midnight.
    pub end_minute: u16,
}

/// One timed event with its column in the group of overlapping events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PositionedItem {
    /// The index of the event in the visible events.
    pub event_index: usize,
    /// The start in minutes after the local midnight.
    pub start_minute: u16,
    /// The end in minutes after the local midnight.
    pub end_minute: u16,
    /// The zero-based column of the event in its group.
    pub column: u16,
    /// The number of columns in its group.
    pub columns: u16,
}

/// The part of the day that the time grid shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimelineViewport {
    /// The first shown minute after the local midnight.
    pub start_minute: u16,
    /// The number of minutes that one grid row covers.
    pub minutes_per_row: u16,
    /// The number of grid rows.
    pub rows: u16,
}

impl TimelineViewport {
    /// Gives the first minute after the shown part, at most the end of the day.
    pub fn end_minute(self) -> u16 {
        self.start_minute
            .saturating_add(self.minutes_per_row.saturating_mul(self.rows))
            .min(MINUTES_PER_DAY)
    }

    /// Gives the grid row of a minute, or `None` if the minute is not shown.
    pub fn row_for(self, minute: u16) -> Option<u16> {
        if minute < self.start_minute || minute >= self.end_minute() {
            return None;
        }
        Some((minute - self.start_minute) / self.minutes_per_row)
    }

    /// Gives the first row and the row count of a minute range, or `None` if it is not shown.
    pub fn rows_for_range(self, start: u16, end: u16) -> Option<(u16, u16)> {
        let visible_start = start.max(self.start_minute);
        let visible_end = end.min(self.end_minute());
        if visible_end <= visible_start {
            return None;
        }
        let row = (visible_start - self.start_minute) / self.minutes_per_row;
        let last_row = (visible_end - 1 - self.start_minute) / self.minutes_per_row;
        Some((row, last_row.saturating_sub(row).saturating_add(1)))
    }
}

/// Gives the first instant of `date` in `zone`, so that a DST gap at midnight does not lose the day.
pub(crate) fn local_midnight_in(zone: &TimeZone, date: Date) -> Timestamp {
    local_time::start_of_day(zone, date).map_or_else(
        || instant::from_utc(date.to_datetime(Time::midnight())),
        |value| value.timestamp(),
    )
}

/// Clips a timed event to one calendar day of `zone`, so that tests and a fixed clock do not
/// depend on the machine. The renderer lays out the all-day events on its own, so this gives
/// `None` for them.
pub fn item_for_day_in(
    zone: &TimeZone,
    event_index: usize,
    start: Timestamp,
    end: Timestamp,
    all_day: bool,
    day: Date,
) -> Option<TimelineItem> {
    if all_day || end < start {
        return None;
    }
    let day_start = local_midnight_in(zone, day);
    let day_end = local_midnight_in(zone, day + 1.day());
    // A zero-length event at the day start belongs to that day.
    if start >= day_end || (end <= day_start && start < day_start) {
        return None;
    }
    let (clipped_start, clipped_end) = (start.max(day_start), end.min(day_end));
    // After a DST gap at 00:00, the day starts at 01:00 local, not at minute 0.
    let start_minute = u16::try_from(minute_of_day(
        clipped_start.to_zoned_datetime(zone.clone()).time(),
    ))
    .unwrap_or(MINUTES_PER_DAY);
    let wall_end_minute = u16::try_from(minute_of_day(
        clipped_end.to_zoned_datetime(zone.clone()).time(),
    ))
    .map_or(MINUTES_PER_DAY, |minute| minute.min(MINUTES_PER_DAY));
    let end_minute = if end >= day_end {
        MINUTES_PER_DAY
    } else if wall_end_minute > start_minute {
        wall_end_minute
    } else {
        // In a DST overlap, the wall end can come before the wall start. An event shorter than
        // one minute gets one minute, so that the grid draws one row for it.
        let elapsed = clipped_end.duration_since(clipped_start).as_mins();
        start_minute
            .saturating_add(u16::try_from(elapsed).unwrap_or(MINUTES_PER_DAY).max(1))
            .min(MINUTES_PER_DAY)
    };
    (end_minute > start_minute).then_some(TimelineItem {
        event_index,
        start_minute,
        end_minute,
    })
}

/// Gives the minutes after midnight of a time of day, so that a time maps to a grid row.
pub(crate) fn minute_of_day(time: Time) -> i32 {
    i32::from(time.hour()) * 60 + i32::from(time.minute())
}

/// Gives the time of day of a minute after midnight, or `None` from minute 1440 on.
pub(crate) fn time_of_minute(minute: u16) -> Option<Time> {
    let hour = i8::try_from(minute / 60).ok()?;
    let minute = i8::try_from(minute % 60).ok()?;
    Time::new(hour, minute, 0, 0).ok()
}

/// Assigns a column to each event. Events that only touch at their ends share a column. A group
/// of overlapping events uses as many columns as its densest overlap needs.
pub fn layout_overlaps(items: &[TimelineItem]) -> Vec<PositionedItem> {
    let mut sorted = items.to_vec();
    sorted.sort_by_key(|item| (item.start_minute, item.end_minute, item.event_index));
    let mut output = Vec::with_capacity(sorted.len());
    let mut component_start = 0;
    while component_start < sorted.len() {
        let mut component_end = component_start + 1;
        let mut furthest_end = sorted[component_start].end_minute;
        while component_end < sorted.len() && sorted[component_end].start_minute < furthest_end {
            furthest_end = furthest_end.max(sorted[component_end].end_minute);
            component_end += 1;
        }

        let mut column_ends: Vec<u16> = Vec::new();
        let position_start = output.len();
        for item in &sorted[component_start..component_end] {
            let column = column_ends
                .iter()
                .position(|end| *end <= item.start_minute)
                .unwrap_or_else(|| {
                    column_ends.push(0);
                    column_ends.len() - 1
                });
            column_ends[column] = item.end_minute;
            output.push(PositionedItem {
                event_index: item.event_index,
                start_minute: item.start_minute,
                end_minute: item.end_minute,
                column: to_u16(column),
                columns: 0,
            });
        }
        let columns = to_u16(column_ends.len());
        for positioned in &mut output[position_start..] {
            positioned.columns = columns;
        }
        component_start = component_end;
    }
    output
}

#[cfg(test)]
mod tests;
