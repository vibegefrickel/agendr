//! The move target of a drop: the new time of the dragged event.

use crate::{
    app::{
        App, ClockZone,
        drag::{DragSessionError, EventMoveTarget},
        move_event::shift_local_days,
    },
    hit_test::CalendarHitTarget,
    model::Event,
};
use chrono::{Duration, NaiveDate, NaiveTime, TimeZone, Utc};

impl App {
    /// Gives the move target under the pointer. A timed drop on a slot keeps the grabbed offset.
    /// A drop on a Month cell or an all-day lane keeps the grabbed day. A timed Month drop keeps the
    /// local start time.
    pub(super) fn drag_move_target(
        zone: ClockZone,
        event: &Event,
        hit_target: &CalendarHitTarget,
        grab_offset_minutes: i64,
        grab_offset_days: i64,
    ) -> Result<EventMoveTarget, DragSessionError> {
        let grabbed_first_date = |date: &NaiveDate| {
            date.checked_sub_signed(Duration::days(grab_offset_days))
                .ok_or(DragSessionError::OutOfRange)
        };
        if event.all_day {
            let date = match hit_target {
                CalendarHitTarget::AllDayRow { date }
                | CalendarHitTarget::EmptyCalendarCell { date } => grabbed_first_date(date)?,
                _ => return Err(DragSessionError::InvalidTarget),
            };
            return Self::all_day_move_target(event, date);
        }

        let (date, minute) = match hit_target {
            CalendarHitTarget::TimedSlot { date, minute } => (date, minute),
            CalendarHitTarget::EmptyCalendarCell { date } => {
                return Ok(Self::timed_cell_target(
                    zone,
                    event,
                    grabbed_first_date(date)?,
                ));
            }
            _ => return Err(DragSessionError::InvalidTarget),
        };
        let time = NaiveTime::from_num_seconds_from_midnight_opt(u32::from(*minute) * 60, 0)
            .ok_or(DragSessionError::InvalidTarget)?;
        let local = date
            .and_time(time)
            .checked_sub_signed(Duration::minutes(grab_offset_minutes))
            .ok_or(DragSessionError::OutOfRange)?;
        let start = zone
            .from_local_datetime(&local)
            .single()
            .ok_or(DragSessionError::InvalidLocalTime)?
            .with_timezone(&Utc);
        Ok(EventMoveTarget::Timed {
            start,
            end: start + (event.end - event.start),
        })
    }

    /// Moves an all-day event to start on `date`. The event keeps its number of days.
    fn all_day_move_target(
        event: &Event,
        date: NaiveDate,
    ) -> Result<EventMoveTarget, DragSessionError> {
        let (old_start, old_end_exclusive) = event
            .all_day_date_range()
            .ok_or(DragSessionError::LegacyAllDay)?;
        let span = old_end_exclusive.signed_duration_since(old_start);
        let end_date_exclusive = date
            .checked_add_signed(span)
            .ok_or(DragSessionError::OutOfRange)?;
        Ok(EventMoveTarget::AllDay {
            start_date: date,
            end_date_exclusive,
        })
    }

    /// Moves a timed event to a Month cell. The keyboard day shift keeps the wall-clock start
    /// across a DST change, and the end follows the start, so that the duration stays.
    fn timed_cell_target(zone: ClockZone, event: &Event, date: NaiveDate) -> EventMoveTarget {
        let start_date = event.start.with_timezone(&zone).date_naive();
        let days = date.signed_duration_since(start_date).num_days();
        let start = shift_local_days(zone, event.start, days);
        EventMoveTarget::Timed {
            start,
            end: start + (event.end - event.start),
        }
    }
}
