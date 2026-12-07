//! The move target of a drop: the new time of the dragged event.

use crate::model::local_time;
use crate::{
    app::{
        App,
        drag::{DragSessionError, EventMoveTarget},
        move_event::{day_span, shift_local_days},
    },
    hit_test::CalendarHitTarget,
    layout::time_of_minute,
    model::Event,
};
use jiff::{SignedDuration, civil::Date, tz::TimeZone};

impl App {
    /// Gives the move target under the pointer. A timed drop on a slot keeps the grabbed offset.
    /// A drop on a Month cell or an all-day lane keeps the grabbed day. A timed Month drop keeps
    /// the local start time.
    pub(super) fn drag_move_target(
        zone: &TimeZone,
        event: &Event,
        hit_target: &CalendarHitTarget,
        grab_offset_minutes: i64,
        grab_offset_days: i64,
    ) -> Result<EventMoveTarget, DragSessionError> {
        let grabbed_first_date = |date: &Date| {
            day_span(grab_offset_days)
                .and_then(|span| date.checked_sub(span).ok())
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
        let time = time_of_minute(*minute).ok_or(DragSessionError::InvalidTarget)?;
        let local = date
            .to_datetime(time)
            .checked_sub(SignedDuration::from_mins(grab_offset_minutes))
            .ok()
            .ok_or(DragSessionError::OutOfRange)?;
        let start = local_time::resolve(zone, local)
            .single()
            .ok_or(DragSessionError::InvalidLocalTime)?
            .timestamp();
        Ok(EventMoveTarget::Timed {
            start,
            end: start + event.end.duration_since(event.start),
        })
    }

    /// Moves an all-day event to start on `date`. The event keeps its number of days.
    fn all_day_move_target(event: &Event, date: Date) -> Result<EventMoveTarget, DragSessionError> {
        let (old_start, old_end_exclusive) = event
            .all_day_date_range()
            .ok_or(DragSessionError::LegacyAllDay)?;
        let span = old_end_exclusive - old_start;
        let end_date_exclusive = date
            .checked_add(span)
            .ok()
            .ok_or(DragSessionError::OutOfRange)?;
        Ok(EventMoveTarget::AllDay {
            start_date: date,
            end_date_exclusive,
        })
    }

    /// Moves a timed event to a Month cell. The keyboard day shift keeps the wall-clock start
    /// across a DST change, and the end follows the start, so that the duration stays.
    fn timed_cell_target(zone: &TimeZone, event: &Event, date: Date) -> EventMoveTarget {
        let start_date = event.start.to_zoned_datetime(zone.clone()).date();
        let days = i64::from((date - start_date).get_days());
        let start = shift_local_days(zone, event.start, days);
        EventMoveTarget::Timed {
            start,
            end: start + event.end.duration_since(event.start),
        }
    }
}
