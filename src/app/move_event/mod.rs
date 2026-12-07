//! The keyboard move and resize of the selected event, and the update that moves an event.

use crate::model::local_time::{self, LocalInstants};
use crate::{
    app::{
        App, AppCommand, Modal, RecurringMutation, action::UserAction, drag::EventMoveTarget,
        event_form::RecurrenceMutationAction, worker::EventMutation,
    },
    model::{
        AlarmMutation, Event, EventDraft, EventSpan, EventTimeInput, EventTimeMutation,
        RecurrenceMutationScope,
    },
};
use jiff::{SignedDuration, Span, Timestamp, civil::Date, tz::TimeZone};

/// Gives a span of whole days, or `None` beyond the range of a span, so that a far move is an
/// out-of-range move and no panic.
pub(super) fn day_span(days: i64) -> Option<Span> {
    Span::new().try_days(days).ok()
}

/// Moves an instant by local calendar days, because a day is not 24 hours across a DST change.
pub(super) fn shift_local_days(zone: &TimeZone, instant: Timestamp, days: i64) -> Timestamp {
    // A local round trip moves the second hour of a fall-back night to the first hour.
    if days == 0 {
        return instant;
    }
    let local = instant.to_zoned_datetime(zone.clone()).datetime();
    let second_fold = matches!(
        local_time::resolve(zone, local),
        LocalInstants::Ambiguous(_, later) if later.timestamp() == instant
    );
    let shifted = day_span(days)
        .and_then(|span| local.checked_add(span).ok())
        .and_then(|local| match local_time::resolve(zone, local) {
            LocalInstants::Ambiguous(earlier, later) => {
                Some(if second_fold { later } else { earlier })
            }
            result => result.earliest(),
        });
    shifted.map_or_else(
        || instant + SignedDuration::from_hours(days * 24),
        |shifted| shifted.timestamp(),
    )
}

/// Gives the interval of a timed event after a move by local days and by minutes. The end
/// follows the start, so that the duration stays across a DST change.
fn shifted_interval(
    zone: &TimeZone,
    event: &Event,
    day_delta: i64,
    minute_delta: i64,
) -> (Timestamp, Timestamp) {
    let start =
        shift_local_days(zone, event.start, day_delta) + SignedDuration::from_mins(minute_delta);
    (start, start + event.end.duration_since(event.start))
}

/// Builds the update that gives the event a new time and keeps all its other fields.
fn moved_event_update(
    event: Event,
    time: EventTimeInput,
    time_mutation: EventTimeMutation,
    recurrence_scope: Option<RecurrenceMutationScope>,
) -> EventMutation {
    let span = match recurrence_scope {
        Some(RecurrenceMutationScope::FutureEvents) => EventSpan::FutureEvents,
        _ => EventSpan::ThisEvent,
    };
    let time_zone = event.draft_time_zone();
    EventMutation::Update {
        event: EventDraft {
            id: event.provider_id.clone(),
            occurrence_id: Some(event.id),
            occurrence_start: Some(event.start),
            occurrence_calendar_id: Some(event.calendar_id.clone()),
            calendar_id: event.calendar_id,
            title: event.title,
            time,
            location: event.location,
            notes: event.notes,
            url: event.url,
            time_zone,
            availability: event.availability,
            attendees: vec![],
            alarms: event.alarms,
            recurrence: event.recurrence,
        },
        span,
        recurrence_scope,
        alarms: AlarmMutation::Preserve,
        time_mutation,
    }
}

impl App {
    /// Moves the selected event by days and minutes through the same intent as a drop.
    pub(super) fn move_selected_event(
        &mut self,
        day_delta: i64,
        minute_delta: i64,
    ) -> Option<AppCommand> {
        if self.event_change_is_pending() {
            return None;
        }
        let Some(event) = self.selected_event_ref().cloned() else {
            self.set_error("Select an event first");
            return None;
        };
        let target = if event.all_day {
            // An all-day event has no time of day, so a minute move leaves it in place.
            if day_delta == 0 {
                return None;
            }
            let Some((start_date, end_date_exclusive)) = event.all_day_date_range() else {
                self.set_error("Legacy all-day events must be refreshed before moving");
                return None;
            };
            let shifted = day_span(day_delta).and_then(|span| {
                start_date
                    .checked_add(span)
                    .ok()
                    .zip(end_date_exclusive.checked_add(span).ok())
            });
            let Some((start_date, end_date_exclusive)) = shifted else {
                self.set_error("All-day move is out of range");
                return None;
            };
            EventMoveTarget::AllDay {
                start_date,
                end_date_exclusive,
            }
        } else {
            let (start, end) =
                shifted_interval(&self.clock.zone(), &event, day_delta, minute_delta);
            EventMoveTarget::Timed { start, end }
        };
        self.execute_action(UserAction::MoveEvent {
            event_id: event.id,
            target,
        })
    }

    /// Moves the end of the selected timed event. The start stays where it is.
    pub(super) fn resize_selected_event(&mut self, duration_delta: i64) -> Option<AppCommand> {
        if self.event_change_is_pending() {
            return None;
        }
        let Some(event) = self.selected_event_ref().cloned() else {
            self.set_error("Select an event first");
            return None;
        };
        if event.has_recurrence || event.all_day {
            self.set_error("Use the event editor for recurring or all-day events");
            return None;
        }
        let (start, end) = (event.start, event.end);
        // Like a move intent, the resize reads the event again from the visible events.
        let event = self.action_event(&event.id)?;
        let target = EventMoveTarget::Timed { start, end };
        let (_, time_mutation) = self.checked_move(&event, target, None)?;
        let Ok(time) =
            EventTimeInput::timed(start, end + SignedDuration::from_mins(duration_delta))
        else {
            self.set_error("Event duration must remain positive");
            return None;
        };
        Some(moved_event_update(event, time, time_mutation, None).into())
    }

    /// Tells whether the snapshot still lacks the result of the last event change. A key move,
    /// a drop and the editor read the snapshot, so during that time they use the old start.
    pub(in crate::app) const fn event_change_is_pending(&self) -> bool {
        self.active_mutation_session.is_some() || self.pending_selection.is_some()
    }

    /// Gives the update that moves `event` to `target`, or asks for the scope of a series.
    pub(super) fn begin_move_event(
        &mut self,
        event: Event,
        target: EventMoveTarget,
        recurrence_scope: Option<RecurrenceMutationScope>,
    ) -> Option<AppCommand> {
        let (time, time_mutation) = self.checked_move(&event, target, recurrence_scope)?;
        Some(moved_event_update(event, time, time_mutation, recurrence_scope).into())
    }

    /// Gives the new time of a move. A rejected move sets the error, and a series without a
    /// scope opens the scope question.
    fn checked_move(
        &mut self,
        event: &Event,
        target: EventMoveTarget,
        recurrence_scope: Option<RecurrenceMutationScope>,
    ) -> Option<(EventTimeInput, EventTimeMutation)> {
        if !self
            .calendar(&event.calendar_id)
            .is_some_and(|calendar| calendar.is_writable)
        {
            self.set_error("This calendar is read-only");
            return None;
        }
        if event.has_recurrence && recurrence_scope.is_none() {
            self.enter_modal(Modal::RecurringScope(RecurringMutation {
                event_id: event.id.clone(),
                action: RecurrenceMutationAction::Move(target),
            }));
            return None;
        }
        match target {
            EventMoveTarget::Timed { start, end } => self.timed_move(event, start, end),
            EventMoveTarget::AllDay {
                start_date,
                end_date_exclusive,
            } => self.all_day_move(event, start_date, end_date_exclusive),
        }
    }

    /// Rejects a timed move that changes the duration of the event.
    fn timed_move(
        &mut self,
        event: &Event,
        start: Timestamp,
        end: Timestamp,
    ) -> Option<(EventTimeInput, EventTimeMutation)> {
        if event.all_day {
            self.set_error("All-day events require a calendar-date move target");
            return None;
        }
        if event.end <= event.start {
            // The helper writes a timed range only with an end after the start.
            self.set_error("Use the event editor to give this event an end after its start");
            return None;
        }
        // `timed` rejects an end at or before the start.
        let time = EventTimeInput::timed(start, end)
            .ok()
            .filter(|_| end - start == event.end - event.start);
        let Some(time) = time else {
            self.set_error("Timed moves must preserve event duration");
            return None;
        };
        Some((time, EventTimeMutation::ReplaceLegacy))
    }

    /// Rejects an all-day move that changes the number of calendar days.
    fn all_day_move(
        &mut self,
        event: &Event,
        start_date: Date,
        end_date_exclusive: Date,
    ) -> Option<(EventTimeInput, EventTimeMutation)> {
        let Some((old_start, old_end_exclusive)) = event.all_day_date_range() else {
            self.set_error("Legacy all-day events must be refreshed before moving");
            return None;
        };
        if end_date_exclusive <= start_date
            || end_date_exclusive.duration_since(start_date)
                != old_end_exclusive.duration_since(old_start)
        {
            self.set_error("All-day moves must preserve the calendar-date span");
            return None;
        }
        // The dates carry the change. The legacy instants stay as the provider sent them.
        let Ok(time) = EventTimeInput::legacy_all_day_unknown(event.start, event.end) else {
            self.set_error("This event has no valid time interval");
            return None;
        };
        Some((
            time,
            EventTimeMutation::ReplaceAllDay {
                start_date,
                end_date_exclusive,
            },
        ))
    }
}

#[cfg(test)]
mod tests;
