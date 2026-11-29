//! The day grid of the Month level: the month title, the week number column, the day columns,
//! the cells and the row budget of a cell. The grid shows the weeks of one month only.

use super::content_inner;
use crate::{
    app::{App, Zoom},
    model::Event,
};
use jiff::{ToSpan as _, civil::Date};
use ratatui::layout::{Constraint, Layout, Rect};
use tuilibr::cells::to_u16;

/// One cell of the month grid.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MonthCellLayout {
    /// The local calendar date of the cell.
    pub(crate) date: Date,
    /// The full cell, with its top and left grid edge.
    pub(crate) rect: Rect,
    /// The cell without its grid edges: the date header row, then the event rows.
    pub(crate) content: Rect,
    /// Tells whether the date belongs to the shown month. The other cells stay empty.
    pub(crate) in_month: bool,
}

impl MonthCellLayout {
    /// Gives the row of the event at `line`, so that the painter and the hit testing agree.
    pub(crate) fn event_row(&self, line: usize) -> Rect {
        let offset = to_u16(line);
        Rect::new(
            self.content.x,
            self.content.y.saturating_add(1).saturating_add(offset),
            self.content.width,
            1,
        )
    }
}

/// The day grid: rows of seven day cells from a start date.
#[derive(Debug)]
pub(crate) struct DayGridLayout {
    pub(crate) start: Date,
    /// The first row: the name of the shown month.
    pub(crate) title: Rect,
    /// The row of the weekday names, under the title.
    pub(crate) weekday_y: u16,
    /// The week number column, four columns wide, left of the day columns.
    pub(crate) week_number_column: Rect,
    /// The seven day columns, from the first weekday to the last.
    pub(crate) day_columns: Vec<Rect>,
    pub(crate) cells: Vec<MonthCellLayout>,
}

impl DayGridLayout {
    /// Gives the first event row of each cell in a date range, so that a drag ghost covers a row
    /// of the cell that answers the drop. A cell without an event row gets no ghost.
    pub(crate) fn range_rects(&self, start_date: Date, end_date_exclusive: Date) -> Vec<Rect> {
        self.cells
            .iter()
            .filter(|cell| cell.in_month && (start_date..end_date_exclusive).contains(&cell.date))
            .filter(|cell| cell.content.height >= 2)
            .map(|cell| cell.event_row(0))
            .collect()
    }
}

/// The day grid of one frame with the events of each cell. The draw and the hit geometry read
/// the same grid, so that one frame buckets the events only once.
#[derive(Debug)]
pub(crate) struct MonthGrid {
    pub(crate) layout: DayGridLayout,
    /// The events of each cell as indices into the snapshot events, in the order of `cells`.
    cell_events: Vec<Vec<usize>>,
}

impl MonthGrid {
    /// If the level has a usable grid, lays out the day grid and buckets the `visible` events
    /// of its cells. The visible events cover the grid, so no other event has a cell.
    pub(crate) fn new(app: &App, area: Rect, visible: &[usize]) -> Option<Self> {
        let layout = day_grid_layout(app, area)?;
        let cell_events = app.month_cell_indices_by_day(
            visible.iter().copied(),
            layout.start,
            layout.cells.len(),
        );
        Some(Self {
            layout,
            cell_events,
        })
    }

    /// Gives each cell with its events, so that the draw and the hit geometry pair them alike.
    pub(crate) fn cells<'a>(
        &'a self,
        app: &'a App,
    ) -> impl Iterator<Item = (&'a MonthCellLayout, Vec<&'a Event>)> {
        self.layout
            .cells
            .iter()
            .zip(&self.cell_events)
            .map(|(cell, indices)| (cell, app.events_at(indices)))
    }
}

/// Lays out the day grid of the Month level: the month title, the weekday names and the cells.
/// Each cell has a date header and a bounded list of event rows. The grid has the 4 to 6 week
/// rows of the active month, from the week start of its first day. The grid shares event IDs
/// with the timeline, but no geometry.
pub(crate) fn day_grid_layout(app: &App, area: Rect) -> Option<DayGridLayout> {
    if app.zoom != Zoom::Month {
        return None;
    }
    let start = app.month_grid_start();
    let first = app.active_month_start();
    let rows = u16::try_from(i64::from((app.month_grid_end() - start).get_days()) / 7).unwrap_or(6);
    let inner = content_inner(area);
    // The title, the weekday names and the bottom grid edge take three rows.
    if inner.width < 28 || inner.height < rows + 3 {
        return None;
    }
    let mut constraints = vec![Constraint::Length(4)];
    constraints.extend([Constraint::Ratio(1, 7); 7]);
    // The last column and the last row of the area hold the right and the bottom grid edge.
    let grid = Rect::new(inner.x, inner.y, inner.width - 1, inner.height);
    let columns = Layout::horizontal(constraints).split(grid);
    let row_height = ((inner.height - 3) / rows).max(1);
    let cells = (0..rows * 7)
        .map(|cell_index| {
            let column = usize::from(cell_index % 7);
            let row = cell_index / 7;
            let rect = Rect::new(
                columns[column + 1].x,
                inner.y + 2 + row * row_height,
                columns[column + 1].width,
                row_height,
            );
            let date = start + i64::from(cell_index).days();
            MonthCellLayout {
                date,
                rect,
                in_month: date.month() == first.month() && date.year() == first.year(),
                // The renderer paints the grid lines on the top and the left edge of each cell.
                // The content rows and the hit rows come from this same area.
                content: Rect::new(
                    rect.x.saturating_add(1),
                    rect.y.saturating_add(1),
                    rect.width.saturating_sub(1),
                    rect.height.saturating_sub(1),
                ),
            }
        })
        .collect();
    Some(DayGridLayout {
        start,
        title: Rect::new(grid.x, inner.y, grid.width, 1),
        weekday_y: inner.y + 1,
        week_number_column: columns[0],
        day_columns: columns[1..].to_vec(),
        cells,
    })
}

/// Gives the shown event rows and the hidden count. On overflow the last row holds `+N more`.
pub(crate) fn month_row_budget(event_count: usize, content_height: u16) -> (usize, usize) {
    let event_capacity = usize::from(content_height.saturating_sub(1));
    if event_count <= event_capacity {
        (event_count, 0)
    } else if event_capacity == 0 {
        (0, event_count)
    } else {
        let shown = event_capacity - 1;
        (shown, event_count - shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn the_row_budget_keeps_the_last_row_for_the_overflow() {
        assert_eq!(month_row_budget(2, 4), (2, 0));
        assert_eq!(month_row_budget(3, 4), (3, 0));
        assert_eq!(month_row_budget(5, 4), (2, 3));
        assert_eq!(month_row_budget(3, 1), (0, 3));
    }

    #[test]
    fn a_date_range_maps_to_the_first_event_row_of_its_cells() {
        let date = date(2026, 10, 1);
        let cell = |offset: u16, height| MonthCellLayout {
            date: date + i64::from(offset).days(),
            rect: Rect::new(10 + offset * 12, 5, 12, height + 1),
            content: Rect::new(11 + offset * 12, 6, 11, height),
            in_month: true,
        };
        let layout = DayGridLayout {
            start: date,
            title: Rect::default(),
            weekday_y: 0,
            week_number_column: Rect::default(),
            day_columns: Vec::new(),
            cells: vec![cell(0, 5), cell(1, 5), cell(2, 1), cell(3, 5)],
        };
        // The third cell holds only its date header, so it gets no ghost row.
        assert_eq!(
            layout.range_rects(date + 1.day(), date + 3.days()),
            [layout.cells[1].event_row(0)]
        );
        assert!(layout.range_rects(date, date).is_empty());
    }

    #[test]
    fn an_event_row_starts_below_the_date_header() {
        let cell = MonthCellLayout {
            date: date(2026, 10, 1),
            rect: Rect::new(10, 5, 12, 6),
            content: Rect::new(11, 6, 11, 5),
            in_month: true,
        };
        assert_eq!(cell.event_row(0), Rect::new(11, 7, 11, 1));
        assert_eq!(cell.event_row(2), Rect::new(11, 9, 11, 1));
    }
}
