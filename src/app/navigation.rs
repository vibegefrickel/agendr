//! The navigation: the visible date range, its worker request, and the moves of the active
//! date and the zoom.

use crate::{
    app::{
        AgendaAnchor, App, AppCommand, VisibleRangeError, VisibleRangeState, Zoom,
        worker::WorkerCommand,
    },
    layout::{
        FIRST_YEAR, FrameLayout, LAST_YEAR, YearDayCell, YearLayout, content_inner, date_in_year,
        local_midnight_in, year_layout, year_layout_for,
    },
    model::CalendarDateRange,
    range::{RangePriority, RangeReason, RangeRequest},
};
use chrono::{DateTime, Datelike, Duration, Months, NaiveDate, Utc};
use ratatui::layout::Rect;

impl App {
    /// Gives the visible range as instants: local midnight of the first and of the end date.
    pub fn view_range(&self) -> (DateTime<Utc>, DateTime<Utc>) {
        let (start_date, end_date) = self.view_date_range();
        let zone = self.clock.zone();
        (
            local_midnight_in(&zone, start_date),
            local_midnight_in(&zone, end_date),
        )
    }

    /// Gives the visible calendar dates of the zoom level, with an exclusive end. The Agenda
    /// and the day levels start at the active date. A step by one day then moves the drawing
    /// and the request together. The grid levels align to the configured week start. The Month
    /// holds the week rows that it draws. The Year and the Years level ask for the month of the
    /// active date only, because they draw no events.
    pub(super) fn view_date_range(&self) -> (NaiveDate, NaiveDate) {
        match self.zoom {
            Zoom::Fortnight => {
                let start = self.shown_fortnight_start();
                (start, start + Duration::days(14))
            }
            Zoom::Month => (self.month_grid_start(), self.month_grid_end()),
            Zoom::Year | Zoom::Years => {
                let first = self.active_month_start();
                let next = first.checked_add_months(Months::new(1)).unwrap_or(first);
                (first, next)
            }
            Zoom::Agenda | Zoom::Days(_) => {
                let days = self.zoom.window_days().unwrap_or(1).max(1);
                (
                    self.active_date,
                    self.active_date + Duration::days(days.into()),
                )
            }
        }
    }

    /// Gives the first day of the month of the active date.
    pub(crate) fn active_month_start(&self) -> NaiveDate {
        self.active_date - Duration::days(self.active_date.day0().into())
    }

    /// Gives the first cell of the Month grid. That is the configured week start on or before
    /// the first day of the active month.
    pub(crate) fn month_grid_start(&self) -> NaiveDate {
        self.week_start_of(self.active_month_start())
    }

    /// Gives the end of the Month grid, exclusive: the configured week start after the last day
    /// of the active month. The grid has 4 to 6 week rows.
    pub(crate) fn month_grid_end(&self) -> NaiveDate {
        let first = self.active_month_start();
        let next = first.checked_add_months(Months::new(1)).unwrap_or(first);
        self.week_start_of(next - Duration::days(1)) + Duration::days(7)
    }

    /// Gives the first day of the shown Fortnight from the stored start and the active date. A
    /// date inside the 14 days keeps the start. A date in the week after or before them moves
    /// the start by one week. A date farther away aligns the start to its own week.
    pub(crate) fn shown_fortnight_start(&self) -> NaiveDate {
        let date = self.active_date;
        // A start that does not match the configured week start counts as no start.
        let Some(start) = self
            .fortnight_start
            .filter(|start| self.week_start_of(*start) == *start)
        else {
            return self.week_start_of(date);
        };
        match date.signed_duration_since(start).num_days() {
            0..14 => start,
            14..21 => start + Duration::days(7),
            -7..0 => start - Duration::days(7),
            _ => self.week_start_of(date),
        }
    }

    /// Stores the shown Fortnight start, so that the next move of the active date steps from
    /// it. It tells whether the start moved. The other levels keep the stored start.
    pub(crate) fn follow_fortnight(&mut self) -> bool {
        if self.zoom != Zoom::Fortnight {
            return false;
        }
        let start = self.shown_fortnight_start();
        let moved = self.fortnight_start != Some(start);
        self.fortnight_start = Some(start);
        moved
    }

    /// Gives the configured week start on or before `date`. The Fortnight grid starts there.
    pub(crate) fn week_start_of(&self, date: NaiveDate) -> NaiveDate {
        let offset = if self.config.week_start.eq_ignore_ascii_case("sunday") {
            date.weekday().num_days_from_sunday()
        } else {
            date.weekday().num_days_from_monday()
        };
        date - Duration::days(offset.into())
    }

    /// Builds the request of the visible range with a new identity and marks the range as
    /// loading. A reply with an older identity changes nothing.
    pub fn visible_range_request(&mut self) -> RangeRequest {
        let (start, end) = self.view_range();
        let (start_date, end_date_exclusive) = self.view_date_range();
        self.visible_range_request_id = self.visible_range_request_id.wrapping_add(1).max(1);
        let request = RangeRequest {
            id: self.visible_range_request_id,
            start,
            end,
            all_day_range: Some(CalendarDateRange {
                start_date,
                end_date_exclusive,
            }),
            reason: match self.zoom {
                Zoom::Agenda | Zoom::Days(1) => RangeReason::VisibleDay,
                Zoom::Days(_) => RangeReason::VisibleWeek,
                Zoom::Fortnight | Zoom::Month | Zoom::Year | Zoom::Years => {
                    RangeReason::VisibleMonth
                }
            },
            priority: RangePriority::Interactive,
        };
        self.visible_range = Some(request);
        self.visible_range_state = VisibleRangeState::Loading;
        request
    }

    /// Asks for the events of the new range after a click or a resize moved the visible range.
    pub fn range_request_after_change(
        &mut self,
        range_before: (DateTime<Utc>, DateTime<Utc>),
    ) -> Option<AppCommand> {
        (self.view_range() != range_before)
            .then(|| WorkerCommand::EnsureRange(self.visible_range_request()).into())
    }

    /// Records the failure of the visible range. Without a stored request, the failure keeps a
    /// request for the current range, so that the retry has a target.
    pub(super) fn apply_visible_range_failure(&mut self, id: u64, error: String) {
        let range = self.visible_range.unwrap_or_else(|| RangeRequest {
            id,
            start: self.view_range().0,
            end: self.view_range().1,
            all_day_range: {
                let (start_date, end_date_exclusive) = self.view_date_range();
                Some(CalendarDateRange {
                    start_date,
                    end_date_exclusive,
                })
            },
            reason: RangeReason::VisibleWeek,
            priority: RangePriority::Interactive,
        });
        self.visible_range_state = VisibleRangeState::Failed(VisibleRangeError {
            request_id: id,
            range,
            error: error.clone(),
            timestamp: self.clock.zoned_now().with_timezone(&Utc),
        });
        self.set_error(error);
    }

    /// Moves the active date by days and drops the selection.
    pub(super) fn navigate_date(&mut self, direction: i32) {
        self.agenda_anchor = AgendaAnchor::Selection;
        self.active_date += Duration::days(i64::from(direction));
        self.clear_event_selection();
        self.reset_timeline_viewport_if_needed();
    }

    /// Moves the active date to the day below or above it on the Year screen. The move keeps its
    /// column, also across a month border. At the edge of the year, it goes on in the next or
    /// the previous year in the same column. Before the first frame, it moves by a week.
    pub(super) fn navigate_year_row(&mut self, direction: i32) {
        let target = self.year_screen_neighbor(
            direction,
            |layout, date| layout.vertical_neighbor(date, direction),
            |layout, cell| layout.column_edge(cell.rect.x, direction),
        );
        match target {
            Some(date) => self.select_date(date),
            None => self.navigate_date(7 * direction),
        }
    }

    /// Moves the active date to the day right or left of it on the Year screen. The move follows
    /// the reading order: along the row, then the next row, also across a month border. At the
    /// edge of the year, it goes on in the next or the previous year. Before the first frame, it
    /// moves by a day.
    pub(super) fn navigate_year_column(&mut self, direction: i32) {
        let target = self.year_screen_neighbor(
            direction,
            |layout, date| layout.horizontal_neighbor(date, direction),
            |layout, _| layout.reading_edge(direction),
        );
        match target {
            Some(date) => self.select_date(date),
            None => self.navigate_date(direction),
        }
    }

    /// Finds the neighbor of the active date on the Year screen of the last frame. `neighbor`
    /// looks in the layout of the active year. When the year has none, `edge` gives the entry
    /// day of the next or the previous year. It starts from the cell of the active date.
    fn year_screen_neighbor(
        &self,
        direction: i32,
        neighbor: impl Fn(&YearLayout, NaiveDate) -> Option<NaiveDate>,
        edge: impl Fn(&YearLayout, &YearDayCell) -> Option<NaiveDate>,
    ) -> Option<NaiveDate> {
        let content = self.content_rect()?;
        let layout = year_layout(self, content)?;
        if let Some(date) = neighbor(&layout, self.active_date) {
            return Some(date);
        }
        let cell = layout.cell_of(self.active_date)?;
        let year = self.active_date.year().checked_add(direction.signum())?;
        edge(&year_layout_for(self, year, content)?, cell)
    }

    /// Moves the active date by `delta` years on the Years screen and keeps the day of the year.
    /// The move stops at the first and the last year of the grid.
    pub(super) fn navigate_years(&mut self, delta: i32) {
        let year = self
            .active_date
            .year()
            .saturating_add(delta)
            .clamp(FIRST_YEAR, LAST_YEAR);
        if let Some(date) = date_in_year(self.active_date, year) {
            self.select_date(date);
        }
    }

    /// Moves a year outside the grid of the Years level to the nearest year of the grid. The
    /// grid then always marks the active date.
    pub(super) fn keep_date_in_years_grid(&mut self) {
        if self.zoom != Zoom::Years {
            return;
        }
        let year = self.active_date.year().clamp(FIRST_YEAR, LAST_YEAR);
        if let Some(date) = date_in_year(self.active_date, year) {
            self.active_date = date;
        }
    }

    /// Opens the Year level on `date`, so that a year picked on the Years screen shows its
    /// months.
    pub(super) fn open_year(&mut self, date: NaiveDate) {
        self.select_date(date);
        self.set_zoom(Zoom::Year);
    }

    /// Makes `date` the active date and drops the selection, as a click on a day cell does.
    pub(super) fn select_date(&mut self, date: NaiveDate) {
        self.agenda_anchor = AgendaAnchor::Selection;
        self.active_date = date;
        self.clear_event_selection();
        self.reset_timeline_viewport_if_needed();
    }

    /// Moves the active date by one period of the zoom level. The period is the window of a
    /// rolling level, a month, a year or a decade.
    pub(super) fn navigate_period(&mut self, direction: i32) {
        self.agenda_anchor = AgendaAnchor::Selection;
        // `H` and `L` move the Fortnight by its 14 days, so that the date keeps its grid.
        let fortnight_start = (self.zoom == Zoom::Fortnight)
            .then(|| {
                self.shown_fortnight_start()
                    .checked_add_signed(Duration::days(14 * i64::from(direction)))
            })
            .flatten();
        let months = match self.zoom {
            Zoom::Month => Some(1),
            Zoom::Year => Some(12),
            Zoom::Years => {
                self.navigate_years(10 * direction);
                return;
            }
            Zoom::Agenda | Zoom::Days(_) | Zoom::Fortnight => None,
        };
        self.active_date = match months {
            Some(months) if direction < 0 => self
                .active_date
                .checked_sub_months(Months::new(months))
                .unwrap_or(self.active_date),
            Some(months) => self
                .active_date
                .checked_add_months(Months::new(months))
                .unwrap_or(self.active_date),
            None => {
                let days = i64::from(self.zoom.window_days().unwrap_or(1));
                self.active_date + Duration::days(days * i64::from(direction))
            }
        };
        self.clear_event_selection();
        self.fortnight_start = fortnight_start.or(self.fortnight_start);
        self.follow_fortnight();
        // A period move always shows other days.
        self.reset_timeline_viewport();
    }

    /// Changes the zoom level and keeps the active date and the selected event.
    pub(super) fn set_zoom(&mut self, zoom: Zoom) {
        self.agenda_anchor = AgendaAnchor::Selection;
        let context = self.selection_context();
        self.zoom = zoom;
        self.restore_selection_context(context);
        self.keep_date_in_years_grid();
        self.follow_fortnight();
        // The Year and the Years level draw no events, so no event key acts there.
        if !zoom.shows_events() {
            self.clear_event_selection();
        }
    }

    /// Moves to the next level in the direction of `step` that fits the last frame. A level
    /// that does not fit is skipped. Without a level that fits, a notice names the next level.
    pub(super) fn step_zoom(&mut self, step: fn(Zoom) -> Option<Zoom>) -> Option<AppCommand> {
        let next = step(self.zoom)?;
        let Some(target) = std::iter::successors(Some(next), |zoom| step(*zoom))
            .find(|zoom| self.zoom_fits(*zoom))
        else {
            self.set_notice(format!(
                "The terminal is too small for the {} level",
                next.name()
            ));
            return None;
        };
        self.set_zoom(target);
        self.close_all_modals();
        Some(WorkerCommand::EnsureRange(self.visible_range_request()).into())
    }

    /// Tells whether the content area of the last frame can show `zoom`. Before the first
    /// frame, every level fits.
    fn zoom_fits(&self, zoom: Zoom) -> bool {
        self.content_size()
            .is_none_or(|(width, height)| zoom.fits(width, height))
    }

    /// Gives the columns and the rows of the content area of the last frame. That area is the
    /// frame without the sidebar, the footer and the block padding. The layouts draw into it.
    fn content_size(&self) -> Option<(u16, u16)> {
        let content = content_inner(self.content_rect()?);
        Some((content.width, content.height))
    }

    /// Gives the content area of the last frame: the frame without the sidebar and the footer.
    fn content_rect(&self) -> Option<Rect> {
        let (width, height) = self.frame_size?;
        Some(FrameLayout::new(Rect::new(0, 0, width, height), self.sidebar_visible).content)
    }

    /// Stores the frame size for the zoom keys. When the current level does not fit the new
    /// size, the zoom moves in to the nearest level that fits. Without such a level, the zoom
    /// stays.
    pub fn fit_zoom_to_frame(&mut self, width: u16, height: u16) {
        self.frame_size = Some((width, height));
        if self.zoom_fits(self.zoom) {
            return;
        }
        if let Some(target) = std::iter::successors(self.zoom.zoom_in(), |zoom| zoom.zoom_in())
            .find(|zoom| self.zoom_fits(*zoom))
        {
            self.set_zoom(target);
        }
    }

    /// Jumps to `today` and drops a selection that is not visible there. In the Agenda, today
    /// owns the first rows until the next navigation.
    pub(crate) fn go_to_today_at(&mut self, today: NaiveDate) -> WorkerCommand {
        let mut context = self.selection_context();
        context.active_date = today;
        self.active_date = today;
        self.restore_selection_context(context);
        self.agenda_anchor = if self.zoom == Zoom::Agenda {
            AgendaAnchor::Today
        } else {
            AgendaAnchor::Selection
        };
        if self.agenda_anchor == AgendaAnchor::Today
            && self
                .selected_event_ref()
                .is_some_and(|event| !event.occurs_on_in(&self.clock.zone(), today))
        {
            self.clear_event_selection();
        }
        self.reset_timeline_viewport_if_needed();
        self.close_all_modals();
        WorkerCommand::EnsureRange(self.visible_range_request())
    }
}
