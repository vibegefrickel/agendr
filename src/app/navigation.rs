//! The navigation: the visible date range, its request to the worker, and the moves of the
//! active date and the view.

use crate::{
    app::{AgendaAnchor, App, View, VisibleRangeError, VisibleRangeState, worker::WorkerCommand},
    layout::local_midnight_in,
    model::CalendarDateRange,
    range::{RangePriority, RangeReason, RangeRequest},
};
use chrono::{DateTime, Datelike, Duration, Months, NaiveDate, Utc};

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

    /// Gives the visible calendar dates of the view, with an exclusive end.
    pub(super) fn view_date_range(&self) -> (NaiveDate, NaiveDate) {
        match self.view {
            View::Day => (self.active_date, self.active_date + Duration::days(1)),
            // The Week view shows seven days from the active date, so that a step by one day
            // moves the drawing and the request together. `H` and `L` move by seven days.
            View::Week => (self.active_date, self.active_date + Duration::days(7)),
            View::Month => {
                let first = self.active_date - Duration::days(self.active_date.day0().into());
                let offset = if self.config.week_start.eq_ignore_ascii_case("sunday") {
                    first.weekday().num_days_from_sunday()
                } else {
                    first.weekday().num_days_from_monday()
                };
                let start = first - Duration::days(offset.into());
                (start, start + Duration::days(42))
            }
            View::Agenda => (self.active_date, self.active_date + Duration::days(60)),
        }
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
            reason: match self.view {
                View::Day => RangeReason::VisibleDay,
                View::Week => RangeReason::VisibleWeek,
                View::Month => RangeReason::VisibleMonth,
                View::Agenda => RangeReason::AgendaPage,
            },
            priority: RangePriority::Interactive,
        };
        self.visible_range = Some(request);
        self.visible_range_state = VisibleRangeState::Loading;
        request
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

    /// Moves the active date by one period of the view: a month, a week or a day.
    pub(super) fn navigate_period(&mut self, direction: i32) {
        self.agenda_anchor = AgendaAnchor::Selection;
        self.active_date = match self.view {
            View::Month if direction < 0 => self
                .active_date
                .checked_sub_months(Months::new(1))
                .unwrap_or(self.active_date),
            View::Month => self
                .active_date
                .checked_add_months(Months::new(1))
                .unwrap_or(self.active_date),
            View::Week => self.active_date + Duration::days(7 * i64::from(direction)),
            _ => self.active_date + Duration::days(i64::from(direction)),
        };
        self.clear_event_selection();
        self.reset_timeline_viewport_if_needed();
    }

    /// Changes the view and keeps the active date and the selected event.
    pub(super) fn set_view(&mut self, view: View) {
        self.agenda_anchor = AgendaAnchor::Selection;
        let context = self.selection_context();
        self.view = view;
        self.restore_selection_context(context);
    }

    /// Jumps to `today` and keeps the selection only if it is visible there. In the Agenda,
    /// today owns the first rows until the next navigation.
    pub(crate) fn go_to_today_at(&mut self, today: NaiveDate) -> WorkerCommand {
        let mut context = self.selection_context();
        context.active_date = today;
        self.active_date = today;
        self.restore_selection_context(context);
        self.agenda_anchor = if self.view == View::Agenda {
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
