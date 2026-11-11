//! The Years level: a grid of years from 1970 as a year selector, one decade in each row. The
//! layout is the only source of the rects. The painter and the hit test read it.

use super::{
    frame::{spread, title_and_grid},
    hit_geometry::screen_rect,
};
use crate::{
    app::App,
    hit_test::{CalendarHitGeometry, CalendarMonthCell, YearHitGeometry},
};
use chrono::{Datelike, NaiveDate};
use ratatui::layout::Rect;

/// The first year of the grid.
pub(crate) const FIRST_YEAR: i32 = 1970;
/// The last year of the grid: the end of the tenth decade.
pub(crate) const LAST_YEAR: i32 = FIRST_YEAR + 99;
/// The years in one row of the grid: one decade.
const YEARS_PER_ROW: u16 = 10;
/// The rows of the grid: ten decades.
const DECADE_ROWS: u16 = 10;
/// The width of one year cell: four digits with one space on each side.
const YEAR_CELL_WIDTH: u16 = 6;
/// The columns and the rows of the year grid, without the title row.
pub(crate) const YEARS_GRID_SIZE: (u16, u16) = (YEARS_PER_ROW * YEAR_CELL_WIDTH, DECADE_ROWS);

/// One year of the grid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct YearsCell {
    /// The year of the cell.
    pub(crate) year: i32,
    /// The cell, one row high and `YEAR_CELL_WIDTH` columns wide.
    pub(crate) rect: Rect,
}

/// The title row and the year cells from 1970 to 2069.
#[derive(Debug, Clone)]
pub(crate) struct YearsLayout {
    /// The row of the title block, above the grid.
    pub(crate) title: Rect,
    /// The cells in year order.
    pub(crate) cells: Vec<YearsCell>,
}

#[cfg(test)]
impl YearsLayout {
    /// Gives the cell of `year`, if the grid shows it.
    pub(crate) fn cell_of(&self, year: i32) -> Option<&YearsCell> {
        self.cells.iter().find(|cell| cell.year == year)
    }
}

/// Gives the date of `year` with the month and the day of `date`, so that a move to another
/// year keeps the day of the year. A 29 February becomes the 28 February in a common year.
pub(crate) fn date_in_year(date: NaiveDate, year: i32) -> Option<NaiveDate> {
    date.with_year(year)
        .or_else(|| NaiveDate::from_ymd_opt(year, date.month(), 28))
}

/// Lays out the title and the year grid in `area`, the content area of the frame. The gaps
/// between the cells and to the edges are equal. The layout is `None` when the area is too
/// small for the grid.
pub(crate) fn years_layout(area: Rect) -> Option<YearsLayout> {
    #[cfg(test)]
    crate::app::count_work(crate::app::FrameWork::YearsLayout);
    let (title, grid) = title_and_grid(area);
    if grid.width < YEARS_GRID_SIZE.0 || grid.height < YEARS_GRID_SIZE.1 {
        return None;
    }
    let cells = (0..YEARS_PER_ROW * DECADE_ROWS)
        .map(|index| {
            let (column, row) = (index % YEARS_PER_ROW, index / YEARS_PER_ROW);
            YearsCell {
                year: FIRST_YEAR + i32::from(index),
                rect: Rect::new(
                    spread(grid.x, grid.width, YEARS_PER_ROW, YEAR_CELL_WIDTH, column),
                    spread(grid.y, grid.height, DECADE_ROWS, 1, row),
                    YEAR_CELL_WIDTH,
                    1,
                ),
            }
        })
        .collect();
    Some(YearsLayout { title, cells })
}

/// Gives the year cells of the Years level for the mouse. Each cell carries the active date in
/// its year, so that a click opens the Year level on the same day of the year.
pub(crate) fn years_hit_geometry(app: &App, layout: &YearsLayout) -> CalendarHitGeometry {
    let cells = layout
        .cells
        .iter()
        .filter_map(|cell| {
            Some(CalendarMonthCell {
                date: date_in_year(app.active_date, cell.year)?,
                rect: screen_rect(cell.rect),
            })
        })
        .collect();
    CalendarHitGeometry::Years(YearHitGeometry { cells })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        config::Config, hit_test::CalendarHitTarget, layout::content_inner, model::Snapshot,
    };

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn the_grid_holds_one_hundred_years_from_1970_with_one_decade_per_row() {
        let layout = years_layout(Rect::new(0, 0, 100, 34)).unwrap();
        assert_eq!(layout.cells.len(), 100);
        assert_eq!(layout.cells[0].year, FIRST_YEAR);
        assert_eq!(layout.cells[99].year, LAST_YEAR);
        assert_eq!(
            LAST_YEAR - FIRST_YEAR + 1,
            i32::from(YEARS_PER_ROW * DECADE_ROWS)
        );
        let row_of = |year| layout.cell_of(year).unwrap().rect.y;
        let column_of = |year| layout.cell_of(year).unwrap().rect.x;
        assert_eq!(row_of(1970), row_of(1979));
        assert!(row_of(1980) > row_of(1979));
        assert_eq!(column_of(1970), column_of(1980));
        assert_eq!(column_of(1981), column_of(2061));
        // The title takes the first row, and the grid starts below it.
        assert!(row_of(1970) > layout.title.y);
    }

    #[test]
    fn the_cells_stay_inside_the_content_and_do_not_overlap() {
        let area = Rect::new(0, 0, 72, 34);
        let inner = content_inner(area);
        let layout = years_layout(area).unwrap();
        for cell in &layout.cells {
            assert!(inner.contains(cell.rect.as_position()), "{}", cell.year);
            assert!(cell.rect.right() <= inner.right(), "{}", cell.year);
            assert!(cell.rect.bottom() <= inner.bottom(), "{}", cell.year);
        }
        for pair in layout.cells.windows(2) {
            assert!(!pair[0].rect.intersects(pair[1].rect), "{}", pair[0].year);
        }
    }

    #[test]
    fn a_small_area_has_no_layout() {
        // The content of 61 columns loses two columns to the padding.
        assert!(years_layout(Rect::new(0, 0, 61, 34)).is_none());
        assert!(years_layout(Rect::new(0, 0, 62, 11)).is_some());
        assert!(years_layout(Rect::new(0, 0, 62, 10)).is_none());
    }

    #[test]
    fn a_date_in_another_year_keeps_its_day_and_a_leap_day_becomes_the_28th() {
        assert_eq!(
            date_in_year(date(2026, 11, 8), 1981),
            Some(date(1981, 11, 8))
        );
        assert_eq!(
            date_in_year(date(2024, 2, 29), 1981),
            Some(date(1981, 2, 28))
        );
        assert_eq!(
            date_in_year(date(2024, 2, 29), 2028),
            Some(date(2028, 2, 29))
        );
    }

    #[test]
    fn a_hit_on_a_year_cell_gives_the_active_day_in_that_year() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.active_date = date(2026, 11, 8);
        let area = Rect::new(0, 0, 100, 34);
        let geometry = years_hit_geometry(&app, &years_layout(area).unwrap());
        let cell = years_layout(area).unwrap().cell_of(1981).unwrap().rect;
        assert_eq!(
            geometry.hit_test(cell.x + cell.width - 1, cell.y),
            CalendarHitTarget::EmptyCalendarCell {
                date: date(1981, 11, 8)
            }
        );
        assert_eq!(
            geometry.hit_test(cell.x + cell.width, cell.y),
            CalendarHitTarget::OutsideCalendar
        );
    }
}
