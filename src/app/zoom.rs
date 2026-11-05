//! The zoom: one timeline with levels from the one-day agenda to the year.

use crate::layout::{MIN_DAY_COLUMNS, TIME_LABEL_COLUMNS};

/// The zoom level of the timeline. The levels go from the closest to the widest.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zoom {
    /// The events of the active date as a list.
    Agenda,
    /// The time grid with this count of day columns from the active date. No key reaches
    /// `Days(1)`, but the `debug-events` renderer and the tests use its single wide column.
    Days(u8),
    /// Two stacked time grids of seven days: the week of the active date from the configured
    /// week start, then the next week.
    Fortnight,
    /// Six rows of seven day cells from the aligned week start.
    Month,
    /// The twelve months of the year of the active date.
    Year,
}

/// The fewest day columns of the time grid that a zoom key reaches.
const FEWEST_DAY_COLUMNS: u8 = 2;
/// The most day columns of the time grid.
const MOST_DAY_COLUMNS: u8 = 13;

impl Zoom {
    /// Gives the next wider level. The widest level has none, because the levels do not wrap.
    pub fn zoom_out(self) -> Option<Self> {
        match self {
            Self::Agenda => Some(Self::Days(FEWEST_DAY_COLUMNS)),
            Self::Days(count) if count < MOST_DAY_COLUMNS => {
                Some(Self::Days((count + 1).max(FEWEST_DAY_COLUMNS)))
            }
            Self::Days(_) => Some(Self::Fortnight),
            Self::Fortnight => Some(Self::Month),
            Self::Month => Some(Self::Year),
            Self::Year => None,
        }
    }

    /// Gives the next closer level. The closest level has none.
    pub fn zoom_in(self) -> Option<Self> {
        match self {
            Self::Agenda => None,
            Self::Days(count) if count > FEWEST_DAY_COLUMNS => {
                Some(Self::Days((count - 1).min(MOST_DAY_COLUMNS)))
            }
            Self::Days(_) => Some(Self::Agenda),
            Self::Fortnight => Some(Self::Days(MOST_DAY_COLUMNS)),
            Self::Month => Some(Self::Fortnight),
            Self::Year => Some(Self::Month),
        }
    }

    /// Gives the days of the window of the level. The Month and the Year level have no fixed
    /// count of days.
    pub fn window_days(self) -> Option<u32> {
        match self {
            Self::Agenda => Some(1),
            Self::Days(count) => Some(u32::from(count)),
            Self::Fortnight => Some(14),
            Self::Month | Self::Year => None,
        }
    }

    /// Tells whether a content area of `width` columns and `height` rows can show the level.
    /// The content area is the frame without the sidebar, the block padding and the footer. The
    /// zoom keys and the resize read this one rule.
    pub fn fits(self, width: u16, height: u16) -> bool {
        let (columns, rows) = self.minimum_size();
        width >= columns && height >= rows
    }

    /// Gives the smallest content area of the level as columns and rows. A level needs at
    /// least the area of the closer levels, so that a zoom in always fits. The day levels from
    /// `Days(2)` on are a run that a zoom key skips when the content is too narrow, so the
    /// Fortnight compares with the start of that run only.
    pub fn minimum_size(self) -> (u16, u16) {
        let own = match self {
            Self::Agenda => (38, 10),
            // The same rule as `TimelineLayout::fits_width`: the time labels and n day columns.
            Self::Days(count) => (
                MIN_DAY_COLUMNS
                    .saturating_mul(u16::from(count))
                    .saturating_add(TIME_LABEL_COLUMNS),
                10,
            ),
            // Two time grids of seven day columns. Each grid has a header and 6 timed rows, and
            // one blank row keeps the grids apart. The same rule as `TimelineLayout::grids`.
            Self::Fortnight => (
                MIN_DAY_COLUMNS
                    .saturating_mul(7)
                    .saturating_add(TIME_LABEL_COLUMNS),
                2 * (1 + 6) + 1,
            ),
            Self::Month => (68, 6 * 4 + 1),
            // Three small months in a row, four rows of months with 8 rows each.
            Self::Year => (3 * 24, 4 * 8 + 1),
        };
        let closer = match self {
            Self::Fortnight => Some(Self::Days(FEWEST_DAY_COLUMNS)),
            _ => self.zoom_in(),
        };
        closer.map_or(own, |closer| {
            let (columns, rows) = closer.minimum_size();
            (own.0.max(columns), own.1.max(rows))
        })
    }

    /// Tells whether the level draws the time grid, so that the scroll keys and the wheel move
    /// its rows.
    pub fn has_time_grid(self) -> bool {
        matches!(self, Self::Days(_) | Self::Fortnight)
    }

    /// Gives the name of the level for the status line and the footer.
    pub fn name(self) -> &'static str {
        match self {
            Self::Agenda => "Agenda",
            Self::Days(1) => "Day",
            Self::Days(2) => "2-day",
            Self::Days(3) => "3-day",
            Self::Days(4) => "4-day",
            Self::Days(5) => "5-day",
            Self::Days(6) => "6-day",
            Self::Days(7) => "7-day",
            Self::Days(8) => "8-day",
            Self::Days(9) => "9-day",
            Self::Days(10) => "10-day",
            Self::Days(11) => "11-day",
            Self::Days(12) => "12-day",
            Self::Days(_) => "13-day",
            Self::Fortnight => "Fortnight",
            Self::Month => "Month",
            Self::Year => "Year",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Zoom;

    /// Collects the levels from `start` in the direction of `step`.
    fn walk(start: Zoom, step: fn(Zoom) -> Option<Zoom>) -> Vec<Zoom> {
        std::iter::successors(Some(start), |zoom| step(*zoom)).collect()
    }

    #[test]
    fn zoom_out_steps_from_the_agenda_to_the_year_and_stops() {
        assert_eq!(
            walk(Zoom::Agenda, Zoom::zoom_out),
            [
                Zoom::Agenda,
                Zoom::Days(2),
                Zoom::Days(3),
                Zoom::Days(4),
                Zoom::Days(5),
                Zoom::Days(6),
                Zoom::Days(7),
                Zoom::Days(8),
                Zoom::Days(9),
                Zoom::Days(10),
                Zoom::Days(11),
                Zoom::Days(12),
                Zoom::Days(13),
                Zoom::Fortnight,
                Zoom::Month,
                Zoom::Year,
            ]
        );
        assert_eq!(Zoom::Year.zoom_out(), None);
    }

    #[test]
    fn zoom_in_steps_back_to_the_agenda_and_stops() {
        let mut levels = walk(Zoom::Year, Zoom::zoom_in);
        levels.reverse();
        assert_eq!(levels, walk(Zoom::Agenda, Zoom::zoom_out));
        assert_eq!(Zoom::Agenda.zoom_in(), None);
    }

    #[test]
    fn the_single_day_level_joins_the_steps_but_no_step_reaches_it() {
        assert_eq!(Zoom::Days(1).zoom_out(), Some(Zoom::Days(2)));
        assert_eq!(Zoom::Days(1).zoom_in(), Some(Zoom::Agenda));
        let reachable = walk(Zoom::Agenda, Zoom::zoom_out);
        for level in [Zoom::Days(0), Zoom::Days(1), Zoom::Days(14)] {
            assert!(!reachable.contains(&level), "{level:?}");
        }
        // A level out of range steps back into the range.
        assert_eq!(Zoom::Days(15).zoom_in(), Some(Zoom::Days(13)));
        assert_eq!(Zoom::Days(15).zoom_out(), Some(Zoom::Fortnight));
        assert_eq!(Zoom::Days(0).zoom_out(), Some(Zoom::Days(2)));
    }

    #[test]
    fn the_window_counts_the_days_of_the_rolling_levels() {
        assert_eq!(Zoom::Agenda.window_days(), Some(1));
        assert_eq!(Zoom::Days(1).window_days(), Some(1));
        assert_eq!(Zoom::Days(5).window_days(), Some(5));
        assert_eq!(Zoom::Fortnight.window_days(), Some(14));
        assert_eq!(Zoom::Month.window_days(), None);
        assert_eq!(Zoom::Year.window_days(), None);
    }

    #[test]
    fn each_level_fits_from_its_minimum_content_size() {
        let minimums = [
            (Zoom::Agenda, 38, 10),
            // The small day levels need the room of the Agenda.
            (Zoom::Days(2), 38, 10),
            (Zoom::Days(6), 43, 10),
            (Zoom::Days(7), 49, 10),
            (Zoom::Days(11), 73, 10),
            (Zoom::Days(13), 85, 10),
            (Zoom::Fortnight, 49, 15),
            (Zoom::Month, 68, 25),
            (Zoom::Year, 72, 33),
        ];
        for (zoom, width, height) in minimums {
            assert_eq!(zoom.minimum_size(), (width, height), "{zoom:?}");
            assert!(zoom.fits(width, height), "{zoom:?}");
            assert!(!zoom.fits(width - 1, height), "{zoom:?}");
            assert!(!zoom.fits(width, height - 1), "{zoom:?}");
        }
    }

    #[test]
    fn a_wider_level_never_needs_less_room_than_a_closer_level_outside_the_day_run() {
        let levels = walk(Zoom::Agenda, Zoom::zoom_out);
        let in_day_run = |zoom: Zoom| matches!(zoom, Zoom::Days(count) if count > 2);
        for (index, level) in levels.iter().enumerate() {
            for closer in &levels[..index] {
                // A zoom key skips the day levels that are too wide, so only they can need
                // more room than a level after them.
                if in_day_run(*closer) && !in_day_run(*level) {
                    continue;
                }
                let (level_columns, level_rows) = level.minimum_size();
                let (closer_columns, closer_rows) = closer.minimum_size();
                assert!(
                    level_columns >= closer_columns && level_rows >= closer_rows,
                    "{level:?} needs less room than {closer:?}"
                );
            }
        }
        // The day run grows by one day column for each step.
        for count in 6..13 {
            assert_eq!(
                Zoom::Days(count + 1).minimum_size().0,
                Zoom::Days(count).minimum_size().0 + 6
            );
        }
    }

    #[test]
    fn the_day_levels_and_the_fortnight_draw_the_time_grid() {
        assert!(Zoom::Days(1).has_time_grid());
        assert!(Zoom::Days(13).has_time_grid());
        assert!(Zoom::Fortnight.has_time_grid());
        assert!(!Zoom::Agenda.has_time_grid());
        assert!(!Zoom::Month.has_time_grid());
        assert!(!Zoom::Year.has_time_grid());
    }

    #[test]
    fn the_name_of_each_level_reads_in_the_status_line() {
        assert_eq!(Zoom::Agenda.name(), "Agenda");
        assert_eq!(Zoom::Days(1).name(), "Day");
        assert_eq!(Zoom::Days(3).name(), "3-day");
        assert_eq!(Zoom::Days(7).name(), "7-day");
        assert_eq!(Zoom::Days(13).name(), "13-day");
        assert_eq!(Zoom::Fortnight.name(), "Fortnight");
        assert_eq!(Zoom::Year.name(), "Year");
    }
}
