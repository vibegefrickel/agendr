//! Pure hit testing of the calendar grid and the Calendar Manager for the mouse.
//!
//! Hit testing only names a calendar target. It does not select, move or change an event.
//! Those actions go through `UserAction`.

use crate::layout::TimelineViewport;
use jiff::civil::Date;
use ratatui::layout::{Position, Rect};

/// A rendered calendar column with its local calendar date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarDayColumn {
    /// The local calendar date of the column.
    pub date: Date,
    /// The bounds of the column on the screen.
    pub rect: Rect,
}

/// A rendered month cell with its local calendar date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarMonthCell {
    /// The local calendar date of the cell.
    pub date: Date,
    /// The bounds of the cell on the screen.
    pub rect: Rect,
}

/// The rendered bounds of an event. Event bounds take precedence over empty slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarEventRegion {
    /// The ID of the event that `EventKit` assigns.
    pub event_id: String,
    /// The bounds of the event on the screen.
    pub rect: Rect,
}

/// The provider-neutral calendar target under a terminal coordinate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalendarHitTarget {
    /// The point lies outside every calendar target.
    OutsideCalendar,
    /// The point lies on a day cell without an event.
    EmptyCalendarCell {
        /// The local calendar date of the cell.
        date: Date,
    },
    /// The point lies on an event.
    ExistingEvent {
        /// The ID of the event under the point.
        event_id: String,
    },
    /// The point lies in the all-day lanes of a day.
    AllDayRow {
        /// The local calendar date of the column.
        date: Date,
    },
    /// The point lies in a time slot of a day column.
    TimedSlot {
        /// The local calendar date of the column.
        date: Date,
        /// The minute of the day where the slot starts.
        minute: u16,
    },
    /// A calendar row of the Calendar Manager list, by its index in the snapshot.
    CalendarRow {
        /// The position of the calendar in the snapshot.
        index: usize,
    },
    /// The details pane of the Calendar Manager.
    CalendarDetails,
}

/// The geometry that a day or week timeline renderer emits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineHitGeometry {
    /// The column bounds that the renderer drew. They keep the rounding of Ratatui at narrow
    /// sizes.
    pub day_columns: Vec<CalendarDayColumn>,
    /// All-day event lanes, excluding the timeline label.
    pub all_day_area: Option<Rect>,
    /// The bounds of the timed part of the grid.
    pub timed_area: Rect,
    /// The first minute, the minutes per row and the number of rows of the grid.
    pub viewport: TimelineViewport,
    /// The bounds of the drawn events.
    pub event_regions: Vec<CalendarEventRegion>,
}

/// The geometry that a month renderer emits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonthHitGeometry {
    /// The drawn day cells.
    pub cells: Vec<CalendarMonthCell>,
    /// The bounds of the drawn events.
    pub event_regions: Vec<CalendarEventRegion>,
}

/// Calendar-view geometry that converts screen positions to logical targets.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CalendarHitGeometry {
    /// The time grid with one column.
    Day(TimelineHitGeometry),
    /// The time grid with more columns.
    Week(TimelineHitGeometry),
    /// The two stacked week grids, from top to bottom.
    Fortnight(Vec<TimelineHitGeometry>),
    /// The day grid of the Month level.
    Month(MonthHitGeometry),
    /// The day cells of the Year level, without events.
    Year(MonthHitGeometry),
    /// The year cells of the Years level, without events. The date of a cell is the active date
    /// in that year.
    Years(MonthHitGeometry),
    /// The two panes of the Calendar Manager.
    CalendarManager(CalendarManagerHitGeometry),
}

/// A drawn calendar row of the Calendar Manager list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CalendarRowRegion {
    /// The position of the calendar in the snapshot.
    pub index: usize,
    /// The bounds of the row on the screen.
    pub rect: Rect,
}

/// The geometry of the Calendar Manager: the visible calendar rows and the details pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CalendarManagerHitGeometry {
    /// The drawn calendar rows.
    pub rows: Vec<CalendarRowRegion>,
    /// The bounds of the details pane.
    pub details: Rect,
}

impl CalendarManagerHitGeometry {
    /// Gives the calendar row or the details pane under a point.
    pub fn hit_test(&self, x: u16, y: u16) -> CalendarHitTarget {
        if let Some(row) = self
            .rows
            .iter()
            .find(|row| row.rect.contains(Position::new(x, y)))
        {
            return CalendarHitTarget::CalendarRow { index: row.index };
        }
        if self.details.contains(Position::new(x, y)) {
            return CalendarHitTarget::CalendarDetails;
        }
        CalendarHitTarget::OutsideCalendar
    }
}

impl CalendarHitGeometry {
    /// Gives the target under a point. The call changes no state.
    pub fn hit_test(&self, x: u16, y: u16) -> CalendarHitTarget {
        match self {
            Self::Day(geometry) | Self::Week(geometry) => geometry.hit_test(x, y),
            Self::Fortnight(grids) => first_hit(grids, |grid| grid.hit_test(x, y)),
            Self::Month(geometry) | Self::Year(geometry) | Self::Years(geometry) => {
                geometry.hit_test(x, y)
            }
            Self::CalendarManager(geometry) => geometry.hit_test(x, y),
        }
    }

    /// Returns the slot under a point and ignores event regions.
    ///
    /// A drop lands on the grid, also where the dragged event or another event covers it.
    pub fn drop_hit_test(&self, x: u16, y: u16) -> CalendarHitTarget {
        match self {
            Self::Day(geometry) | Self::Week(geometry) => geometry.slot_hit_test(x, y),
            Self::Fortnight(grids) => first_hit(grids, |grid| grid.slot_hit_test(x, y)),
            Self::Month(geometry) | Self::Year(geometry) | Self::Years(geometry) => {
                geometry.cell_hit_test(x, y)
            }
            Self::CalendarManager(geometry) => geometry.hit_test(x, y),
        }
    }

    /// Gives the date of the day under a point: a Month cell or a Fortnight day column.
    ///
    /// On these levels the keys act on the active date only. The other levels give no date.
    pub fn day_cell_date(&self, x: u16, y: u16) -> Option<Date> {
        match (self, self.drop_hit_test(x, y)) {
            (Self::Month(_), CalendarHitTarget::EmptyCalendarCell { date })
            | (
                Self::Fortnight(_),
                CalendarHitTarget::AllDayRow { date } | CalendarHitTarget::TimedSlot { date, .. },
            ) => Some(date),
            _ => None,
        }
    }
}

/// Gives the first target inside a grid. The grids do not overlap, so at most one grid answers.
fn first_hit(
    grids: &[TimelineHitGeometry],
    hit: impl Fn(&TimelineHitGeometry) -> CalendarHitTarget,
) -> CalendarHitTarget {
    grids
        .iter()
        .map(hit)
        .find(|target| *target != CalendarHitTarget::OutsideCalendar)
        .unwrap_or(CalendarHitTarget::OutsideCalendar)
}

impl TimelineHitGeometry {
    /// Gives the event or the slot under a point. Event regions come first.
    pub fn hit_test(&self, x: u16, y: u16) -> CalendarHitTarget {
        if let Some(event) = self
            .event_regions
            .iter()
            .rev()
            .find(|event| event.rect.contains(Position::new(x, y)))
        {
            return CalendarHitTarget::ExistingEvent {
                event_id: event.event_id.clone(),
            };
        }
        self.slot_hit_test(x, y)
    }

    /// Resolves a point to an all-day row or a time slot, without event regions.
    pub fn slot_hit_test(&self, x: u16, y: u16) -> CalendarHitTarget {
        let Some(column) = self
            .day_columns
            .iter()
            .find(|column| column.rect.contains(Position::new(x, y)))
        else {
            return CalendarHitTarget::OutsideCalendar;
        };

        if self
            .all_day_area
            .is_some_and(|area| area.contains(Position::new(x, y)))
        {
            return CalendarHitTarget::AllDayRow { date: column.date };
        }
        if !self.timed_area.contains(Position::new(x, y)) {
            return CalendarHitTarget::OutsideCalendar;
        }

        let row = y.saturating_sub(self.timed_area.y);
        if row >= self.viewport.rows {
            return CalendarHitTarget::OutsideCalendar;
        }
        let minute = self
            .viewport
            .start_minute
            .saturating_add(row.saturating_mul(self.viewport.minutes_per_row));
        if minute >= crate::layout::MINUTES_PER_DAY {
            return CalendarHitTarget::OutsideCalendar;
        }
        CalendarHitTarget::TimedSlot {
            date: column.date,
            minute,
        }
    }
}

impl MonthHitGeometry {
    /// Gives the event or the cell under a point. Event regions come first.
    pub fn hit_test(&self, x: u16, y: u16) -> CalendarHitTarget {
        if let Some(event) = self
            .event_regions
            .iter()
            .find(|event| event.rect.contains(Position::new(x, y)))
        {
            return CalendarHitTarget::ExistingEvent {
                event_id: event.event_id.clone(),
            };
        }
        self.cell_hit_test(x, y)
    }

    /// Resolves a point to a month cell, without event regions.
    pub fn cell_hit_test(&self, x: u16, y: u16) -> CalendarHitTarget {
        self.cells
            .iter()
            .find(|cell| cell.rect.contains(Position::new(x, y)))
            .map_or(CalendarHitTarget::OutsideCalendar, |cell| {
                CalendarHitTarget::EmptyCalendarCell { date: cell.date }
            })
    }
}

#[cfg(test)]
mod tests;
