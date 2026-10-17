//! The month grid: the week number column, the day columns, the 42 cells and the row budget of
//! a cell.

use super::content_inner;
use crate::app::App;
use chrono::{Datelike, Duration, NaiveDate};
use ratatui::layout::{Constraint, Layout, Rect};

/// One cell of the month grid.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MonthCellLayout {
    /// The local calendar date of the cell.
    pub(crate) date: NaiveDate,
    /// The full cell, with its top and left grid edge.
    pub(crate) rect: Rect,
    /// The cell without its grid edges: the date header row, then the event rows.
    pub(crate) content: Rect,
}

impl MonthCellLayout {
    /// Gives the row of the event at `line`, so that the painter and the hit testing agree.
    pub(crate) fn event_row(&self, line: usize) -> Rect {
        let offset = u16::try_from(line).unwrap_or(u16::MAX);
        Rect::new(
            self.content.x,
            self.content.y.saturating_add(1).saturating_add(offset),
            self.content.width,
            1,
        )
    }
}

/// The month grid of the active month.
#[derive(Debug)]
pub(crate) struct MonthGridLayout {
    /// The inner area of the view block.
    pub(crate) inner: Rect,
    /// The week number column, if the config shows week numbers.
    pub(crate) week_number_column: Option<Rect>,
    /// The seven day columns, from the first weekday to the last.
    pub(crate) day_columns: Vec<Rect>,
    /// The six weeks of cells, row by row.
    pub(crate) cells: Vec<MonthCellLayout>,
}

/// Month owns a compact presentation model: a date header and a bounded list
/// of rows. It deliberately shares event IDs, but not timeline geometry.
pub(crate) fn month_grid_layout(app: &App, area: Rect) -> Option<MonthGridLayout> {
    let inner = content_inner(area);
    if inner.width < 28 || inner.height < 8 {
        return None;
    }
    let mut constraints = Vec::new();
    if app.config.show_week_numbers {
        constraints.push(Constraint::Length(4));
    }
    constraints.extend([Constraint::Ratio(1, 7); 7]);
    let columns = Layout::horizontal(constraints).split(inner);
    let day_column_start = usize::from(app.config.show_week_numbers);
    let first = app.active_date.with_day(1)?;
    let offset = if app.config.week_start.eq_ignore_ascii_case("sunday") {
        first.weekday().num_days_from_sunday()
    } else {
        first.weekday().num_days_from_monday()
    };
    let grid_start = first - Duration::days(offset.into());
    let row_height = ((inner.height - 1) / 6).max(1);
    let cells = (0..42u16)
        .map(|cell_index| {
            let column = usize::from(cell_index % 7);
            let row = cell_index / 7;
            let rect = Rect::new(
                columns[column + day_column_start].x,
                inner.y + 1 + row * row_height,
                columns[column + day_column_start].width,
                row_height,
            );
            MonthCellLayout {
                date: grid_start + Duration::days(cell_index.into()),
                rect,
                // The Month renderer paints the top/left cell grid edges;
                // all content and hit rows are derived from this same area.
                content: Rect::new(
                    rect.x.saturating_add(1),
                    rect.y.saturating_add(1),
                    rect.width.saturating_sub(1),
                    rect.height.saturating_sub(1),
                ),
            }
        })
        .collect();
    Some(MonthGridLayout {
        inner,
        week_number_column: app.config.show_week_numbers.then_some(columns[0]),
        day_columns: columns[day_column_start..].to_vec(),
        cells,
    })
}

/// Returns (visible event rows, hidden count). On overflow the final usable
/// row is reserved for `+N more`; no event is partially rendered into it.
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

    #[test]
    fn the_row_budget_keeps_the_last_row_for_the_overflow() {
        assert_eq!(month_row_budget(2, 4), (2, 0));
        assert_eq!(month_row_budget(3, 4), (3, 0));
        assert_eq!(month_row_budget(5, 4), (2, 3));
        assert_eq!(month_row_budget(3, 1), (0, 3));
    }

    #[test]
    fn an_event_row_starts_below_the_date_header() {
        let cell = MonthCellLayout {
            date: NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
            rect: Rect::new(10, 5, 12, 6),
            content: Rect::new(11, 6, 11, 5),
        };
        assert_eq!(cell.event_row(0), Rect::new(11, 7, 11, 1));
        assert_eq!(cell.event_row(2), Rect::new(11, 9, 11, 1));
    }
}
