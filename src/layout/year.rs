//! The Year level: twelve small months as a day selector. The layout is the only source of the
//! rects. The painter and the hit test read it.

use super::content_inner;
use crate::{
    app::App,
    hit_test::{CalendarHitGeometry, CalendarMonthCell, ScreenRect, YearHitGeometry},
};
use chrono::{Datelike, Duration, NaiveDate, Weekday};
use ratatui::layout::Rect;

/// The width of one day cell at the smallest scale: two digits and one space.
const DAY_CELL_WIDTH: u16 = 3;
/// The columns of a day number and the space after it. They sit at the right end of a day cell.
const TEXT_WIDTH: u16 = 3;
/// The widest day cell.
const MAX_DAY_CELL_WIDTH: u16 = 5;
/// The width of the day grid of one month block at the smallest scale: seven day cells.
const BLOCK_WIDTH: u16 = 7 * DAY_CELL_WIDTH;
/// The columns that must stay free in one pitch next to a block with wider day cells. This keeps
/// the blocks of a medium terminal at the smallest scale.
const GROWN_PITCH_MARGIN: u16 = 12;
/// The rows of one month block with a blank row between the week rows.
const SPACED_BLOCK_HEIGHT: u16 = BLOCK_HEIGHT + 5;
/// The rows of one month block: title, weekday row and six week rows.
const BLOCK_HEIGHT: u16 = 8;
/// The columns of a wide terminal.
const WIDE_COLUMNS: u16 = 4;
/// The narrow layout becomes the wide layout when one block is at least this many times wider
/// than high. A terminal cell is about twice as high as wide, so 5 gives blocks that look square.
const WIDE_ASPECT_LIMIT: u16 = 5;

/// One day of a month block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct YearDayCell {
    /// The local calendar date of the cell.
    pub(crate) date: NaiveDate,
    /// The cell, one row high. Its width follows the scale of the layout.
    pub(crate) rect: Rect,
}

/// One small month with its rows. The title starts at the column of the first weekday label.
#[derive(Debug, Clone)]
pub(crate) struct YearMonthBlock {
    /// The first day of the month.
    pub(crate) first_day: NaiveDate,
    /// The row of the month name and the year.
    pub(crate) title: Rect,
    /// The row of the weekday names.
    pub(crate) weekdays: Rect,
    /// One cell for each day of the month.
    pub(crate) days: Vec<YearDayCell>,
}

/// The twelve month blocks of the year of the active date.
#[derive(Debug, Clone)]
pub(crate) struct YearLayout {
    /// The blocks from January to December.
    pub(crate) months: Vec<YearMonthBlock>,
    /// The weekdays of the weekday row, from the configured week start.
    pub(crate) weekday_order: [Weekday; 7],
    /// The cell width and the row gap of every block.
    pub(crate) scale: YearScale,
}

impl YearLayout {
    /// Gives every day cell of the year in date order.
    pub(crate) fn cells(&self) -> impl Iterator<Item = &YearDayCell> {
        self.months.iter().flat_map(|block| block.days.iter())
    }
}

/// The size of the day grid of one month block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct YearScale {
    /// The columns of one day cell, from 3 to 5.
    pub(crate) cell_width: u16,
    /// The blank rows between two week rows, 0 or 1.
    pub(crate) row_gap: u16,
}

impl YearScale {
    /// The columns of the day grid of one block.
    pub(crate) fn block_width(self) -> u16 {
        7 * self.cell_width
    }

    /// The rows of one block: the title, the weekday row and six week rows with their gaps.
    pub(crate) fn block_height(self) -> u16 {
        BLOCK_HEIGHT + 5 * self.row_gap
    }

    /// Tells if the blocks need the even spread, because the scale is above the smallest one.
    fn is_grown(self) -> bool {
        self.cell_width > DAY_CELL_WIDTH || self.row_gap > 0
    }
}

/// Picks the largest scale that fits one pitch (the room of one block and its gaps).
fn year_scale(pitch_width: u16, pitch_height: u16) -> YearScale {
    let cell_width = (DAY_CELL_WIDTH..=MAX_DAY_CELL_WIDTH)
        .rev()
        .find(|width| *width == DAY_CELL_WIDTH || pitch_width >= 7 * width + GROWN_PITCH_MARGIN)
        .unwrap_or(DAY_CELL_WIDTH);
    let row_gap = u16::from(pitch_height >= SPACED_BLOCK_HEIGHT);
    YearScale {
        cell_width,
        row_gap,
    }
}

/// Gives the start of block `index` of `count` blocks of `size` in `length`. The gaps between
/// the blocks and to the two edges are equal, apart from a rounding of one.
fn spread(start: u16, length: u16, count: u16, size: u16, index: u16) -> u16 {
    let free = u32::from(length.saturating_sub(count * size));
    let offset = free * u32::from(index + 1) / u32::from(count + 1);
    start + u16::try_from(offset).unwrap_or(0) + index * size
}

/// Gives the number of block columns. Wide terminals use four columns and three rows, all others
/// use three columns and four rows.
fn block_columns(inner: Rect) -> u16 {
    let wide_fits =
        inner.width >= WIDE_COLUMNS * (BLOCK_WIDTH + 3) && inner.height >= 3 * (BLOCK_HEIGHT + 1);
    let narrow_pitch_width = inner.width / 3;
    let narrow_pitch_height = (inner.height / 4).max(1);
    if wide_fits && narrow_pitch_width >= narrow_pitch_height * WIDE_ASPECT_LIMIT {
        WIDE_COLUMNS
    } else {
        3
    }
}

/// Gives the weekdays from the configured week start.
fn weekday_order(app: &App) -> [Weekday; 7] {
    let mut day = app.week_start_of(app.active_date).weekday();
    let mut order = [day; 7];
    for slot in &mut order {
        *slot = day;
        day = day.succ();
    }
    order
}

/// Gives the first day of the month after `first_day`.
fn next_month(first_day: NaiveDate) -> Option<NaiveDate> {
    if first_day.month() == 12 {
        NaiveDate::from_ymd_opt(first_day.year() + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(first_day.year(), first_day.month() + 1, 1)
    }
}

/// Builds one block at `origin`, so that the weekday columns follow the week start.
fn month_block(
    origin: (u16, u16),
    scale: YearScale,
    first_day: NaiveDate,
    order: [Weekday; 7],
) -> YearMonthBlock {
    let (x, y) = origin;
    let first_column = order
        .iter()
        .position(|weekday| *weekday == first_day.weekday())
        .unwrap_or(0);
    let end = next_month(first_day).unwrap_or(first_day);
    let day_count = (end - first_day).num_days();
    let days = (0..day_count)
        .filter_map(|offset| {
            let slot = u16::try_from(first_column)
                .ok()?
                .checked_add(u16::try_from(offset).ok()?)?;
            Some(YearDayCell {
                date: first_day + Duration::days(offset),
                rect: Rect::new(
                    x + slot % 7 * scale.cell_width,
                    y + 2 + slot / 7 * (1 + scale.row_gap),
                    scale.cell_width,
                    1,
                ),
            })
        })
        .collect();
    YearMonthBlock {
        first_day,
        title: Rect::new(
            x + scale.cell_width - TEXT_WIDTH,
            y,
            scale.block_width() - (scale.cell_width - TEXT_WIDTH),
            1,
        ),
        weekdays: Rect::new(x, y + 1, scale.block_width(), 1),
        days,
    }
}

/// Lays out the twelve months in `area`, the content area of the frame. A block that does not fit
/// the area has no place, so the layout is `None` when the area is too small for the grid.
pub(crate) fn year_layout(app: &App, area: Rect) -> Option<YearLayout> {
    let inner = content_inner(area);
    let columns = block_columns(inner);
    let rows = 12 / columns;
    let pitch_width = inner.width / columns;
    let pitch_height = inner.height / rows;
    if pitch_width < BLOCK_WIDTH || pitch_height < BLOCK_HEIGHT {
        return None;
    }
    let scale = year_scale(pitch_width, pitch_height);
    let order = weekday_order(app);
    let mut first_day = NaiveDate::from_ymd_opt(app.active_date.year(), 1, 1)?;
    let mut months = Vec::with_capacity(12);
    for index in 0..12 {
        let (column, row) = (index % columns, index / columns);
        let (x, y) = if scale.is_grown() {
            (
                spread(inner.x, inner.width, columns, scale.block_width(), column),
                spread(inner.y, inner.height, rows, scale.block_height(), row),
            )
        } else {
            (
                inner.x + column * pitch_width + (pitch_width - BLOCK_WIDTH) / 2,
                inner.y + row * pitch_height + (pitch_height - BLOCK_HEIGHT) / 2,
            )
        };
        months.push(month_block((x, y), scale, first_day, order));
        first_day = next_month(first_day)?;
    }
    Some(YearLayout {
        months,
        weekday_order: order,
        scale,
    })
}

/// Gives the day cells of the Year level for the mouse: one cell for each day of the year.
pub(crate) fn year_hit_geometry(app: &App, area: Rect) -> Option<CalendarHitGeometry> {
    let layout = year_layout(app, area)?;
    let cells = layout
        .cells()
        .map(|cell| CalendarMonthCell {
            date: cell.date,
            rect: ScreenRect::new(cell.rect.x, cell.rect.y, cell.rect.width, cell.rect.height),
        })
        .collect();
    Some(CalendarHitGeometry::Year(YearHitGeometry { cells }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, hit_test::CalendarHitTarget, model::Snapshot};

    fn app_in(year: i32, week_start: &str) -> App {
        let config = Config {
            week_start: week_start.into(),
            ..Config::default()
        };
        let date = NaiveDate::from_ymd_opt(year, 11, 5).unwrap();
        App::new_for_test(config, Snapshot::default(), date)
    }

    fn area(width: u16, height: u16) -> Rect {
        Rect::new(0, 0, width, height)
    }

    #[test]
    fn the_layout_has_twelve_blocks_and_one_cell_for_each_day() {
        let layout = year_layout(&app_in(2026, "monday"), area(120, 38)).unwrap();
        assert_eq!(layout.months.len(), 12);
        assert_eq!(layout.cells().count(), 365);
    }

    #[test]
    fn a_leap_year_has_the_twenty_ninth_of_february() {
        let layout = year_layout(&app_in(2028, "monday"), area(120, 38)).unwrap();
        assert_eq!(layout.cells().count(), 366);
        let leap_day = NaiveDate::from_ymd_opt(2028, 2, 29).unwrap();
        assert!(layout.cells().any(|cell| cell.date == leap_day));
    }

    #[test]
    fn no_cells_overlap_and_all_stay_inside_the_area() {
        for (width, height) in [(74, 37), (120, 40), (200, 50)] {
            let bounds = area(width, height);
            let layout = year_layout(&app_in(2026, "monday"), bounds).unwrap();
            let cells: Vec<Rect> = layout.cells().map(|cell| cell.rect).collect();
            for (index, rect) in cells.iter().enumerate() {
                assert_eq!(bounds.intersection(*rect), *rect, "{rect:?} at {width}");
                assert!(
                    cells[index + 1..]
                        .iter()
                        .all(|other| !rect.intersects(*other))
                );
            }
        }
    }

    #[test]
    fn a_click_on_a_day_gives_that_day() {
        let app = app_in(2026, "monday");
        let Some(CalendarHitGeometry::Year(geometry)) = year_hit_geometry(&app, area(120, 40))
        else {
            panic!("the Year level gives year geometry");
        };
        assert_eq!(geometry.cells.len(), 365);
        for cell in &geometry.cells {
            let (x, y) = (cell.rect.x + 1, cell.rect.y);
            assert_eq!(
                geometry.hit_test(x, y),
                CalendarHitTarget::EmptyCalendarCell { date: cell.date }
            );
        }
    }

    #[test]
    fn the_week_start_moves_the_columns() {
        let first_of_november = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
        let column_of = |week_start: &str| {
            let layout = year_layout(&app_in(2026, week_start), area(120, 40)).unwrap();
            let block = &layout.months[10];
            let cell = block
                .days
                .iter()
                .find(|c| c.date == first_of_november)
                .unwrap();
            (cell.rect.x - block.title.x) / DAY_CELL_WIDTH
        };
        // 1 November 2026 is a Sunday.
        assert_eq!(column_of("monday"), 6);
        assert_eq!(column_of("sunday"), 0);
    }

    #[test]
    fn wide_terminals_use_four_columns_and_narrow_ones_three() {
        let columns = |width, height| {
            let layout = year_layout(&app_in(2026, "monday"), area(width, height)).unwrap();
            let first_row_y = layout.months[0].title.y;
            layout
                .months
                .iter()
                .filter(|b| b.title.y == first_row_y)
                .count()
        };
        assert_eq!(columns(120, 40), 3);
        assert_eq!(columns(200, 50), 4);
    }

    #[test]
    fn a_medium_terminal_keeps_the_smallest_scale() {
        for (width, height) in [(74, 37), (120, 40)] {
            let layout = year_layout(&app_in(2026, "monday"), area(width, height)).unwrap();
            assert_eq!(layout.scale.cell_width, 3, "{width}x{height}");
            assert_eq!(layout.scale.row_gap, 0, "{width}x{height}");
            assert_eq!(layout.months[0].weekdays.width, 21);
            assert!(layout.cells().all(|cell| cell.rect.width == 3));
        }
    }

    #[test]
    fn a_large_terminal_gets_wider_cells_and_a_gap_between_the_week_rows() {
        let layout = year_layout(&app_in(2026, "monday"), area(200, 50)).unwrap();
        assert_eq!(layout.scale.cell_width, 5);
        assert_eq!(layout.scale.row_gap, 1);
        let first = &layout.months[0];
        assert_eq!(first.weekdays.width, 7 * layout.scale.cell_width);
        let rows: Vec<u16> = first.days.iter().map(|cell| cell.rect.y).collect();
        assert_eq!(rows[0], first.title.y + 2);
        assert!(rows.contains(&(first.title.y + 4)));
        assert!(!rows.contains(&(first.title.y + 3)));
    }

    #[test]
    fn the_blocks_spread_with_equal_gaps_to_each_other_and_to_the_edges() {
        let bounds = area(200, 50);
        let layout = year_layout(&app_in(2026, "monday"), bounds).unwrap();
        let inner = content_inner(bounds);
        let width = layout.scale.block_width();
        let height = layout.scale.block_height();
        let first_row = layout.months[0].title.y;
        let xs: Vec<u16> = layout
            .months
            .iter()
            .filter(|block| block.title.y == first_row)
            .map(|block| block.weekdays.x)
            .collect();
        let mut ys: Vec<u16> = layout.months.iter().map(|b| b.title.y).collect();
        ys.dedup();
        let gaps = |positions: &[u16], size: u16, start: u16, end: u16| {
            let mut gaps = vec![positions[0] - start];
            gaps.extend(positions.windows(2).map(|pair| pair[1] - pair[0] - size));
            gaps.push(end - positions[positions.len() - 1] - size);
            gaps
        };
        for gaps in [
            gaps(&xs, width, inner.x, inner.x + inner.width),
            gaps(&ys, height, inner.y, inner.y + inner.height),
        ] {
            let (least, most) = (gaps.iter().min().unwrap(), gaps.iter().max().unwrap());
            assert!(most - least <= 1, "{gaps:?}");
            assert!(*least >= 1, "{gaps:?}");
        }
    }

    #[test]
    fn a_click_on_any_column_of_a_wide_cell_selects_the_day() {
        let app = app_in(2026, "monday");
        let bounds = area(200, 50);
        let layout = year_layout(&app, bounds).unwrap();
        let Some(CalendarHitGeometry::Year(geometry)) = year_hit_geometry(&app, bounds) else {
            panic!("no year geometry");
        };
        for cell in layout.cells().filter(|cell| cell.rect.width == 5) {
            for column in 0..cell.rect.width {
                assert_eq!(
                    geometry.hit_test(cell.rect.x + column, cell.rect.y),
                    CalendarHitTarget::EmptyCalendarCell { date: cell.date },
                    "column {column}"
                );
            }
        }
    }

    #[test]
    fn the_title_starts_at_the_first_weekday_label_at_every_scale() {
        for (width, height) in [(120, 40), (200, 50)] {
            let layout = year_layout(&app_in(2026, "monday"), area(width, height)).unwrap();
            let scale = layout.scale;
            for block in &layout.months {
                let first_cell = block.days.iter().map(|cell| cell.rect.x).min().unwrap();
                assert_eq!(block.title.x, block.weekdays.x + scale.cell_width - 3);
                assert_eq!(block.title.x, first_cell + scale.cell_width - 3);
            }
        }
    }

    #[test]
    fn a_too_small_area_gives_no_layout() {
        assert!(year_layout(&app_in(2026, "monday"), area(40, 12)).is_none());
    }
}
