//! The pointer input, the drag session and the move and resize of events.

use crate::{
    app::{
        AgendaAnchor, App, AppCommand, ClockZone, Modal, RecurringMutation, View,
        event_form::RecurrenceMutationAction,
        keys::UserAction,
        worker::{EventMutation, WorkerCommand},
    },
    hit_test::{CalendarHitGeometry, CalendarHitTarget},
    input::{PointerAction, PointerEvent},
    model::{
        AlarmMutation, Event, EventDraft, EventSpan, EventTimeInput, EventTimeMutation,
        RecurrenceMutationScope,
    },
};
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc};

/// A move target retains the event's temporal identity. Timed values are
/// instants; all-day values are floating calendar dates with an exclusive end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventMoveTarget {
    Timed {
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    },
    AllDay {
        start_date: NaiveDate,
        end_date_exclusive: NaiveDate,
    },
}

/// Lifecycle of a pointer-independent drag intent. A future pointer adapter
/// owns gesture recognition; this state only records what is being previewed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DragState {
    #[default]
    Idle,
    Pressed,
    Dragging,
    Preview,
    Dropped,
}

/// UI-only state for a prospective event move. It never contacts a backend or
/// changes an event. A completed session yields `UserAction::MoveEvent` for
/// the normal dispatcher to validate and execute later.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DragSession {
    pub event_id: Option<String>,
    pub origin: Option<CalendarHitTarget>,
    pub current_target: Option<CalendarHitTarget>,
    /// The drop target under the press. A release on the same target is a click, not a drop.
    pub press_target: Option<CalendarHitTarget>,
    /// The minutes between the event start and the grabbed slot. A drop keeps this offset.
    pub grab_offset_minutes: i64,
    pub state: DragState,
}

/// Presentation data derived from a valid drag preview. Timed previews retain
/// local-wall-clock display information; all-day previews retain only their
/// floating calendar-date ranges.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DragPreview {
    Timed {
        event_id: String,
        title: String,
        original_start: DateTime<Utc>,
        original_end: DateTime<Utc>,
        proposed_start: DateTime<Utc>,
        proposed_end: DateTime<Utc>,
        current_target: CalendarHitTarget,
    },
    AllDay {
        event_id: String,
        title: String,
        original_start_date: NaiveDate,
        original_end_date_exclusive: NaiveDate,
        proposed_start_date: NaiveDate,
        proposed_end_date_exclusive: NaiveDate,
        current_target: CalendarHitTarget,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DragSessionError {
    NoActiveSession,
    InvalidOrigin,
    StaleEvent,
    ReadOnlyCalendar,
    LegacyAllDay,
    InvalidTarget,
    InvalidLocalTime,
    OutOfRange,
}

impl DragSessionError {
    fn message(self) -> &'static str {
        match self {
            Self::NoActiveSession => "No active drag session",
            Self::InvalidOrigin => "Drag must start on the selected event",
            Self::StaleEvent => "Event no longer exists",
            Self::ReadOnlyCalendar => "This calendar is read-only",
            Self::LegacyAllDay => "Legacy all-day events must be refreshed before moving",
            Self::InvalidTarget => "Drop target cannot move this event",
            Self::InvalidLocalTime => "Drop time is ambiguous or invalid in the local time zone",
            Self::OutOfRange => "Drop target is out of range",
        }
    }
}

/// Moves an instant by local calendar days, because a day is not 24 hours across a DST change.
fn shift_local_days(zone: ClockZone, instant: DateTime<Utc>, days: i64) -> DateTime<Utc> {
    let shifted = instant
        .with_timezone(&zone)
        .naive_local()
        .checked_add_signed(Duration::days(days))
        .and_then(|local| zone.from_local_datetime(&local).earliest());
    shifted.map_or_else(
        || instant + Duration::days(days),
        |shifted| shifted.with_timezone(&Utc),
    )
}

impl DragSession {
    fn start(&mut self, event_id: String, origin: CalendarHitTarget) {
        self.event_id = Some(event_id);
        self.origin = Some(origin);
        self.current_target = None;
        self.press_target = None;
        self.grab_offset_minutes = 0;
        self.state = DragState::Pressed;
    }

    fn update(&mut self, target: CalendarHitTarget, preview_is_valid: bool) {
        self.current_target = Some(target);
        self.state = if preview_is_valid {
            DragState::Preview
        } else {
            DragState::Dragging
        };
    }

    fn cancel(&mut self) {
        *self = Self::default();
    }
}

impl App {
    /// Accepts provider-neutral pointer input. Press, release, move, and
    /// cancellation are intentionally inert until a future drag adapter is
    /// introduced; wheel scrolling preserves existing navigation behavior.
    pub fn handle_pointer(&mut self, pointer: PointerEvent) -> Option<UserAction> {
        self.handle_pointer_with_hit_test(pointer, None)
    }

    /// Connects a provider-neutral pointer event to a snapshot of calendar
    /// geometry. This starts and previews drags only; a release returns a move
    /// intent for a caller to dispatch later and never executes it itself.
    pub fn handle_pointer_with_hit_test(
        &mut self,
        pointer: PointerEvent,
        geometry: Option<&CalendarHitGeometry>,
    ) -> Option<UserAction> {
        match pointer.action {
            PointerAction::Press
                if pointer.button == Some(crate::input::PointerButton::Primary) =>
            {
                let position = pointer.position?;
                let geometry = geometry?;
                let CalendarHitTarget::ExistingEvent { event_id } =
                    geometry.hit_test(position.x, position.y)
                else {
                    return None;
                };
                // A Month event in another cell needs that cell as the active date.
                // Otherwise `selected_event_ref` filters the event out.
                let previous_date = self.active_date;
                if let Some(date) = geometry.month_cell_date(position.x, position.y) {
                    self.active_date = date;
                }
                // Pointer and keyboard focus must resolve the same concrete
                // occurrence before a drag is considered.
                self.agenda_anchor = AgendaAnchor::Selection;
                if !self.select_visible_event_id(&event_id) {
                    self.active_date = previous_date;
                }
                // The session starts without a check. A click on a read-only event is a
                // selection. The drag error appears only when the pointer leaves the press target.
                let press_target = geometry.drop_hit_test(position.x, position.y);
                let grab_offset = self.grab_offset_minutes(&event_id, &press_target);
                self.drag_session.start(
                    event_id.clone(),
                    CalendarHitTarget::ExistingEvent { event_id },
                );
                self.drag_session.press_target = Some(press_target);
                self.drag_session.grab_offset_minutes = grab_offset;
                None
            }
            PointerAction::Move if self.drag_session.event_id.is_some() => {
                if let (Some(position), Some(geometry)) = (pointer.position, geometry) {
                    let target = geometry.drop_hit_test(position.x, position.y);
                    if self.drag_session.state == DragState::Pressed
                        && self.drag_session.press_target.as_ref() == Some(&target)
                    {
                        return None;
                    }
                    self.update_drag_preview(target);
                }
                None
            }
            PointerAction::Release if self.drag_session.event_id.is_some() => {
                if let (Some(position), Some(geometry)) = (pointer.position, geometry) {
                    let target = geometry.drop_hit_test(position.x, position.y);
                    // A release on the press target is a selection. It is not a drop.
                    if self.drag_session.press_target.as_ref() == Some(&target) {
                        self.cancel_drag_session();
                        return None;
                    }
                    self.update_drag_preview(target);
                }
                let action = self.drop_drag_session();
                if action.is_none() {
                    self.cancel_drag_session();
                }
                action
            }
            PointerAction::Cancel => {
                self.cancel_drag_session();
                None
            }
            _ => {
                // The wheel belongs to the popup, not to the grid behind it.
                if !self.popup_is_open() {
                    self.handle_pointer_navigation(pointer);
                }
                None
            }
        }
    }

    /// Tells whether a popup covers the grid. The sidebar focus covers nothing.
    pub fn popup_is_open(&self) -> bool {
        self.mode().is_calendar_manager()
            || self
                .modal()
                .is_some_and(|modal| !matches!(modal, Modal::Calendars))
    }

    /// Asks for the events of the new range when a click moved the visible range.
    pub fn range_request_after_pointer(
        &mut self,
        range_before: (DateTime<Utc>, DateTime<Utc>),
    ) -> Option<AppCommand> {
        (self.view_range() != range_before)
            .then(|| WorkerCommand::EnsureRange(self.visible_range_request()).into())
    }

    /// Measures where the press grabbed a timed event, so that a drop keeps the grip.
    fn grab_offset_minutes(&self, event_id: &str, press: &CalendarHitTarget) -> i64 {
        let CalendarHitTarget::TimedSlot { date, minute } = press else {
            return 0;
        };
        let Some(event) = self
            .visible_events()
            .into_iter()
            .find(|event| event.id == event_id && !event.all_day)
        else {
            return 0;
        };
        let Some(time) = NaiveTime::from_num_seconds_from_midnight_opt(u32::from(*minute) * 60, 0)
        else {
            return 0;
        };
        let start = event.start.with_timezone(&self.clock.zone()).naive_local();
        let grabbed = date
            .and_time(time)
            .signed_duration_since(start)
            .num_minutes();
        let last_minute = (event.end - event.start).num_minutes().saturating_sub(1);
        grabbed.clamp(0, last_minute.max(0))
    }

    fn handle_pointer_navigation(&mut self, pointer: PointerEvent) {
        match pointer.action {
            PointerAction::Scroll { delta_y, .. }
                if delta_y > 0 && matches!(self.view, View::Day | View::Week) =>
            {
                self.scroll_timeline(60);
            }
            PointerAction::Scroll { delta_y, .. }
                if delta_y < 0 && matches!(self.view, View::Day | View::Week) =>
            {
                self.scroll_timeline(-60);
            }
            PointerAction::Scroll { delta_y, .. } if delta_y > 0 => self.move_selection(1),
            PointerAction::Scroll { delta_y, .. } if delta_y < 0 => self.move_selection(-1),
            _ => {}
        }
    }

    /// Starts a UI-only drag session. This records no mutation and makes no
    /// backend call; the event is checked again when the session is dropped.
    pub fn start_drag_session(&mut self, event_id: String, origin: CalendarHitTarget) -> bool {
        let matches_origin = matches!(
            &origin,
            CalendarHitTarget::ExistingEvent {
                event_id: origin_id
            } if origin_id == &event_id
        );
        if !matches_origin {
            self.set_drag_error(DragSessionError::InvalidOrigin);
            return false;
        }
        if self.drag_event(&event_id).is_err() {
            return false;
        }
        self.drag_session.start(event_id, origin);
        true
    }

    /// Updates the target shown by a future pointer adapter. Invalid targets
    /// remain visible as a dragging state, but can never produce a move intent.
    pub fn update_drag_preview(&mut self, target: CalendarHitTarget) -> bool {
        let Some(event_id) = self.drag_session.event_id.clone() else {
            self.set_drag_error(DragSessionError::NoActiveSession);
            return false;
        };
        let Ok(event) = self.drag_event(&event_id) else {
            return false;
        };
        let valid = Self::drag_move_target(
            self.clock.zone(),
            &event,
            &target,
            self.drag_session.grab_offset_minutes,
        )
        .is_ok();
        self.drag_session.update(target, valid);
        valid
    }

    /// Cancels a prospective drag without changing application or event state.
    pub fn cancel_drag_session(&mut self) {
        self.drag_session.cancel();
    }

    /// Returns render-only preview data for a current valid drag. This does
    /// not update session state, selection, event data, or backend state.
    pub fn drag_preview(&self) -> Option<DragPreview> {
        if self.drag_session.state != DragState::Preview {
            return None;
        }
        let event_id = self.drag_session.event_id.as_ref()?;
        let current_target = self.drag_session.current_target.clone()?;
        let event = self
            .visible_events()
            .into_iter()
            .find(|event| event.id == *event_id)?;
        if !self
            .calendar(&event.calendar_id)
            .is_some_and(|calendar| calendar.is_writable)
        {
            return None;
        }
        let target = Self::drag_move_target(
            self.clock.zone(),
            event,
            &current_target,
            self.drag_session.grab_offset_minutes,
        )
        .ok()?;
        match target {
            EventMoveTarget::Timed { start, end } => Some(DragPreview::Timed {
                event_id: event.id.clone(),
                title: event.title.clone(),
                original_start: event.start,
                original_end: event.end,
                proposed_start: start,
                proposed_end: end,
                current_target,
            }),
            EventMoveTarget::AllDay {
                start_date,
                end_date_exclusive,
            } => {
                let (original_start_date, original_end_date_exclusive) =
                    event.all_day_date_range()?;
                Some(DragPreview::AllDay {
                    event_id: event.id.clone(),
                    title: event.title.clone(),
                    original_start_date,
                    original_end_date_exclusive,
                    proposed_start_date: start_date,
                    proposed_end_date_exclusive: end_date_exclusive,
                    current_target,
                })
            }
        }
    }

    /// Turns the current valid preview into the existing move intent. This is
    /// intentionally separate from `execute_action`: callers decide when to
    /// dispatch the returned action through the normal workflow.
    pub fn drop_drag_session(&mut self) -> Option<UserAction> {
        let Some(event_id) = self.drag_session.event_id.clone() else {
            self.set_drag_error(DragSessionError::NoActiveSession);
            return None;
        };
        // The event check comes first, so that a read-only error is not hidden.
        let event = self.drag_event(&event_id).ok()?;
        let Some(target) = self.drag_session.current_target.clone() else {
            self.set_drag_error(DragSessionError::InvalidTarget);
            return None;
        };
        let target = match Self::drag_move_target(
            self.clock.zone(),
            &event,
            &target,
            self.drag_session.grab_offset_minutes,
        ) {
            Ok(target) => target,
            Err(error) => {
                self.set_drag_error(error);
                return None;
            }
        };
        // A drop on the current time moves nothing. It needs no undo record.
        let unchanged = match &target {
            EventMoveTarget::Timed { start, end } => *start == event.start && *end == event.end,
            EventMoveTarget::AllDay {
                start_date,
                end_date_exclusive,
            } => event.all_day_date_range() == Some((*start_date, *end_date_exclusive)),
        };
        if unchanged {
            return None;
        }
        self.drag_session.state = DragState::Dropped;
        Some(UserAction::MoveEvent { event_id, target })
    }

    fn set_drag_error(&mut self, error: DragSessionError) {
        self.set_error(error.message());
    }

    fn drag_event(&mut self, event_id: &str) -> Result<Event, DragSessionError> {
        let Some(event) = self
            .visible_events()
            .into_iter()
            .find(|event| event.id == event_id)
            .cloned()
        else {
            self.set_drag_error(DragSessionError::StaleEvent);
            return Err(DragSessionError::StaleEvent);
        };
        if !self
            .calendar(&event.calendar_id)
            .is_some_and(|calendar| calendar.is_writable)
        {
            self.set_drag_error(DragSessionError::ReadOnlyCalendar);
            return Err(DragSessionError::ReadOnlyCalendar);
        }
        if event.all_day && event.all_day_date_range().is_none() {
            self.set_drag_error(DragSessionError::LegacyAllDay);
            return Err(DragSessionError::LegacyAllDay);
        }
        Ok(event)
    }

    fn drag_move_target(
        zone: ClockZone,
        event: &Event,
        hit_target: &CalendarHitTarget,
        grab_offset_minutes: i64,
    ) -> Result<EventMoveTarget, DragSessionError> {
        if event.all_day {
            let date = match hit_target {
                CalendarHitTarget::AllDayRow { date }
                | CalendarHitTarget::EmptyCalendarCell { date } => *date,
                _ => return Err(DragSessionError::InvalidTarget),
            };
            let (old_start, old_end_exclusive) = event
                .all_day_date_range()
                .ok_or(DragSessionError::LegacyAllDay)?;
            let span = old_end_exclusive.signed_duration_since(old_start);
            let end_date_exclusive = date
                .checked_add_signed(span)
                .ok_or(DragSessionError::OutOfRange)?;
            return Ok(EventMoveTarget::AllDay {
                start_date: date,
                end_date_exclusive,
            });
        }

        let CalendarHitTarget::TimedSlot { date, minute } = hit_target else {
            return Err(DragSessionError::InvalidTarget);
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

    pub(super) fn move_selected_event(
        &mut self,
        day_delta: i64,
        minute_delta: i64,
    ) -> Option<AppCommand> {
        let Some(event) = self.selected_event_ref().cloned() else {
            self.set_error("Select an event first");
            return None;
        };
        let target = if event.all_day {
            let Some((start_date, end_date_exclusive)) = event.all_day_date_range() else {
                self.set_error("Legacy all-day events must be refreshed before moving");
                return None;
            };
            let Some(start_date) = start_date.checked_add_signed(Duration::days(day_delta)) else {
                self.set_error("All-day move is out of range");
                return None;
            };
            let Some(end_date_exclusive) =
                end_date_exclusive.checked_add_signed(Duration::days(day_delta))
            else {
                self.set_error("All-day move is out of range");
                return None;
            };
            EventMoveTarget::AllDay {
                start_date,
                end_date_exclusive,
            }
        } else {
            let zone = self.clock.zone();
            let minutes = Duration::minutes(minute_delta);
            EventMoveTarget::Timed {
                start: shift_local_days(zone, event.start, day_delta) + minutes,
                end: shift_local_days(zone, event.end, day_delta) + minutes,
            }
        };
        self.execute_action(UserAction::MoveEvent {
            event_id: event.id,
            target,
        })
    }

    pub(super) fn resize_selected_event(&mut self, duration_delta: i64) -> Option<AppCommand> {
        let Some(event) = self.selected_event_ref().cloned() else {
            self.set_error("Select an event first");
            return None;
        };
        if event.has_recurrence || event.all_day {
            self.set_error("Use the event editor for recurring or all-day events");
            return None;
        }
        self.move_selected_event(0, 0)
            .and_then(|command| match command {
                AppCommand::Event(EventMutation::Update {
                    event: mut draft,
                    span,
                    recurrence_scope,
                    alarms,
                    time_mutation,
                }) => {
                    let EventTimeInput::Timed { start, end } = draft.time else {
                        unreachable!("timed resize creates a timed movement request")
                    };
                    let end = end + Duration::minutes(duration_delta);
                    let Ok(time) = EventTimeInput::timed(start, end) else {
                        self.set_error("Event duration must remain positive");
                        return None;
                    };
                    draft.time = time;
                    let mutation = EventMutation::Update {
                        event: draft,
                        span,
                        recurrence_scope,
                        alarms,
                        time_mutation,
                    };
                    Some(mutation.into())
                }
                _ => None,
            })
    }

    pub(super) fn begin_move_event(
        &mut self,
        event: Event,
        target: EventMoveTarget,
        recurrence_scope: Option<RecurrenceMutationScope>,
    ) -> Option<AppCommand> {
        if !self
            .calendar(&event.calendar_id)
            .is_some_and(|calendar| calendar.is_writable)
        {
            self.set_error("This calendar is read-only");
            return None;
        }
        if event.has_recurrence && recurrence_scope.is_none() {
            self.enter_modal(Modal::RecurringScope(RecurringMutation {
                event_id: event.id,
                action: RecurrenceMutationAction::Move(target),
            }));
            return None;
        }

        let (time, time_mutation) = match target {
            EventMoveTarget::Timed { start, end } => {
                if event.all_day {
                    self.set_error("All-day events require a calendar-date move target");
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
                (time, EventTimeMutation::ReplaceLegacy)
            }
            EventMoveTarget::AllDay {
                start_date,
                end_date_exclusive,
            } => {
                let Some((old_start, old_end_exclusive)) = event.all_day_date_range() else {
                    self.set_error("Legacy all-day events must be refreshed before moving");
                    return None;
                };
                if end_date_exclusive <= start_date
                    || end_date_exclusive.signed_duration_since(start_date)
                        != old_end_exclusive.signed_duration_since(old_start)
                {
                    self.set_error("All-day moves must preserve the calendar-date span");
                    return None;
                }
                let Ok(time) = EventTimeInput::legacy_all_day_unknown(event.start, event.end)
                else {
                    self.set_error("This event has no valid time interval");
                    return None;
                };
                (
                    time,
                    EventTimeMutation::ReplaceAllDay {
                        start_date,
                        end_date_exclusive,
                    },
                )
            }
        };
        let span = match recurrence_scope {
            Some(RecurrenceMutationScope::FutureEvents) => EventSpan::FutureEvents,
            _ => EventSpan::ThisEvent,
        };
        let time_zone = event.draft_time_zone();
        let mutation = EventMutation::Update {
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
        };
        Some(mutation.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{
            Clock, Mode,
            test_support::{app_with_mock_events, key},
            worker::WorkerUpdate,
        },
        backend::CalendarBackend,
        config::Config,
        model::Snapshot,
    };
    use chrono::{Datelike, Timelike};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    fn pointer(
        x: u16,
        y: u16,
        action: PointerAction,
        button: Option<crate::input::PointerButton>,
    ) -> PointerEvent {
        PointerEvent {
            position: Some(crate::input::PointerPosition { x, y }),
            button,
            action,
        }
    }

    fn timed_drag_geometry(event_id: &str) -> CalendarHitGeometry {
        CalendarHitGeometry::Day(crate::hit_test::TimelineHitGeometry {
            day_columns: vec![crate::hit_test::CalendarDayColumn {
                date: Clock::System.today(),
                rect: crate::hit_test::ScreenRect::new(10, 10, 20, 10),
            }],
            all_day_area: None,
            timed_area: crate::hit_test::ScreenRect::new(10, 10, 20, 10),
            viewport: crate::layout::TimelineViewport {
                start_minute: 8 * 60,
                minutes_per_row: 60,
                rows: 10,
            },
            event_regions: vec![crate::hit_test::CalendarEventRegion {
                event_id: event_id.into(),
                rect: crate::hit_test::ScreenRect::new(10, 10, 20, 1),
            }],
        })
    }

    #[tokio::test]
    async fn trusted_all_day_move_uses_floating_date_identity() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let event: Event = serde_json::from_value(serde_json::json!({
            "id": "trusted-reschedule-event",
            "calendarId": "personal",
            "title": "Holiday",
            "start": "2026-09-09T00:00:00Z",
            "end": "2026-09-10T00:00:00Z",
            "allDay": true,
            "allDayStartDate": "2026-09-10",
            "allDayEndDateExclusive": "2026-09-11",
        }))
        .unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events: vec![event],
                ..Snapshot::default()
            },
        );
        app.view = View::Day;
        app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        let Some(AppCommand::Event(EventMutation::Update {
            time_mutation:
                EventTimeMutation::ReplaceAllDay {
                    start_date,
                    end_date_exclusive,
                },
            ..
        })) = app.move_selected_event(1, 0)
        else {
            panic!("trusted all-day movement must generate an update request");
        };
        assert_eq!(start_date, NaiveDate::from_ymd_opt(2026, 9, 11).unwrap());
        assert_eq!(
            end_date_exclusive,
            NaiveDate::from_ymd_opt(2026, 9, 12).unwrap()
        );
    }

    #[tokio::test]
    async fn drag_session_previews_and_returns_a_timed_move_action_without_execution() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let origin = CalendarHitTarget::ExistingEvent {
            event_id: event.id.clone(),
        };
        assert!(app.start_drag_session(event.id.clone(), origin));
        assert_eq!(app.drag_session.state, DragState::Pressed);

        let target = CalendarHitTarget::TimedSlot {
            date: event.start.with_timezone(&ClockZone::Machine).date_naive(),
            minute: 15 * 60,
        };
        assert!(app.update_drag_preview(target));
        assert_eq!(app.drag_session.state, DragState::Preview);
        assert!(matches!(
            app.drag_preview(),
            Some(DragPreview::Timed {
                proposed_start,
                proposed_end,
                ..
            }) if proposed_start.with_timezone(&ClockZone::Machine).hour() == 15
                && proposed_end - proposed_start == event.end - event.start
        ));

        let Some(UserAction::MoveEvent { event_id, target }) = app.drop_drag_session() else {
            panic!("a valid preview must produce, but not execute, a move action");
        };
        assert_eq!(event_id, event.id);
        let EventMoveTarget::Timed { start, end } = target else {
            panic!("timed event must keep a timed move target");
        };
        assert_eq!(start.with_timezone(&ClockZone::Machine).hour(), 15);
        assert_eq!(end - start, event.end - event.start);
        assert_eq!(app.drag_session.state, DragState::Dropped);
    }

    #[tokio::test]
    async fn drag_session_can_cancel_and_rejects_invalid_or_stale_drops() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        assert!(app.start_drag_session(
            event.id.clone(),
            CalendarHitTarget::ExistingEvent {
                event_id: event.id.clone(),
            },
        ));
        assert!(!app.update_drag_preview(CalendarHitTarget::OutsideCalendar));
        assert_eq!(app.drag_session.state, DragState::Dragging);
        assert!(app.drop_drag_session().is_none());

        app.cancel_drag_session();
        assert_eq!(app.drag_session, DragSession::default());

        assert!(app.start_drag_session(
            event.id.clone(),
            CalendarHitTarget::ExistingEvent {
                event_id: event.id.clone(),
            },
        ));
        assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
            date: event.start.with_timezone(&ClockZone::Machine).date_naive(),
            minute: 15 * 60,
        }));
        app.snapshot.events.clear();
        assert!(app.drop_drag_session().is_none());
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Event no longer exists")
        );
    }

    #[tokio::test]
    async fn drag_session_all_day_preview_uses_calendar_dates_without_instants() {
        let (mut app, _) = app_with_mock_events().await;
        let start = Clock::System.today();
        let mut event = app.snapshot.events[0].clone();
        event.id = "drag-all-day".into();
        event.calendar_id = "personal".into();
        event.all_day = true;
        event.all_day_start_date = Some(start);
        event.all_day_end_date_exclusive = Some(start + Duration::days(3));
        app.snapshot.events = vec![event];
        app.view = View::Day;
        app.active_date = start;
        let event = app.snapshot.events[0].clone();
        assert!(app.start_drag_session(
            event.id.clone(),
            CalendarHitTarget::ExistingEvent { event_id: event.id },
        ));
        assert!(app.update_drag_preview(CalendarHitTarget::AllDayRow {
            date: start + Duration::days(5),
        }));
        assert!(matches!(
            app.drag_preview(),
            Some(DragPreview::AllDay {
                proposed_start_date,
                proposed_end_date_exclusive,
                ..
            }) if proposed_start_date == start + Duration::days(5)
                && proposed_end_date_exclusive == start + Duration::days(8)
        ));

        let Some(UserAction::MoveEvent {
            target:
                EventMoveTarget::AllDay {
                    start_date,
                    end_date_exclusive,
                },
            ..
        }) = app.drop_drag_session()
        else {
            panic!("trusted all-day preview must produce a calendar-date intent");
        };
        assert_eq!(start_date, start + Duration::days(5));
        assert_eq!(end_date_exclusive, start + Duration::days(8));
    }

    fn primary(x: u16, y: u16, action: PointerAction) -> PointerEvent {
        pointer(x, y, action, Some(crate::input::PointerButton::Primary))
    }

    #[tokio::test]
    async fn a_click_on_a_writable_event_selects_it_and_shows_no_drop_error() {
        let (mut app, _) = app_with_mock_events().await;
        let geometry = timed_drag_geometry("mock-review");
        let _ = app
            .handle_pointer_with_hit_test(primary(12, 10, PointerAction::Press), Some(&geometry));
        let action = app
            .handle_pointer_with_hit_test(primary(12, 10, PointerAction::Release), Some(&geometry));
        assert!(action.is_none());
        assert!(app.visible_status().is_none());
        assert_eq!(app.drag_session.state, DragState::Idle);
    }

    #[tokio::test]
    async fn a_drag_over_the_rows_of_the_event_itself_moves_it() {
        let (mut app, _) = app_with_mock_events().await;
        let mut geometry = timed_drag_geometry("mock-review");
        if let CalendarHitGeometry::Day(timeline) = &mut geometry {
            timeline.event_regions[0].rect = crate::hit_test::ScreenRect::new(10, 10, 20, 4);
        }
        let _ = app
            .handle_pointer_with_hit_test(primary(12, 10, PointerAction::Press), Some(&geometry));
        let action = app
            .handle_pointer_with_hit_test(primary(12, 11, PointerAction::Release), Some(&geometry));
        assert!(matches!(action, Some(UserAction::MoveEvent { .. })));
    }

    #[tokio::test]
    async fn a_month_click_on_an_event_in_another_cell_makes_it_selectable() {
        let (mut app, _) = app_with_mock_events().await;
        app.view = View::Month;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let date = event.start.with_timezone(&app.clock.zone()).date_naive();
        app.active_date = if date.day() > 1 {
            date - Duration::days(1)
        } else {
            date + Duration::days(1)
        };
        let rect = crate::hit_test::ScreenRect::new(10, 10, 20, 1);
        let geometry = CalendarHitGeometry::Month(crate::hit_test::MonthHitGeometry {
            cells: vec![crate::hit_test::CalendarMonthCell { date, rect }],
            event_regions: vec![crate::hit_test::CalendarEventRegion {
                event_id: event.id.clone(),
                rect,
            }],
        });
        let _ = app
            .handle_pointer_with_hit_test(primary(12, 10, PointerAction::Press), Some(&geometry));
        assert_eq!(app.active_date, date);
        assert_eq!(
            app.selected_event_ref().map(|found| &found.id),
            Some(&event.id)
        );
    }

    #[tokio::test]
    async fn moving_by_a_day_keeps_the_local_time_across_a_dst_change() {
        use chrono::TimeZone as _;
        let (mut app, _) = app_with_mock_events().await;
        let berlin = chrono_tz::Europe::Berlin;
        let start = berlin.with_ymd_and_hms(2026, 10, 24, 9, 0, 0).unwrap();
        app.clock = Clock::Fixed(start);
        app.view = View::Day;
        app.active_date = start.date_naive();
        let id = {
            let event = app
                .snapshot
                .events
                .iter_mut()
                .find(|event| event.id == "mock-review")
                .unwrap();
            event.start = start.with_timezone(&Utc);
            event.end = event.start + Duration::hours(1);
            event.id.clone()
        };
        app.select_visible_event_id(&id);
        let Some(AppCommand::Event(EventMutation::Update { event: draft, .. })) =
            app.move_selected_event(1, 0)
        else {
            panic!("a timed move must produce an update request");
        };
        let (moved_start, _) = draft.time.as_timed_range().unwrap();
        assert_eq!(moved_start.with_timezone(&berlin).hour(), 9);
        assert_eq!(moved_start.with_timezone(&berlin).day(), 25);
    }

    /// A two-hour event from 10:00 to 12:00 today, drawn on the rows 12 and 13.
    async fn two_hour_event_app() -> (App, CalendarHitGeometry) {
        let (mut app, _) = app_with_mock_events().await;
        let day = Clock::System.today();
        let event = app
            .snapshot
            .events
            .iter_mut()
            .find(|event| event.id == "mock-review")
            .unwrap();
        event.start = crate::ui::test_support::fixture_local_time(day, "10:00");
        event.end = crate::ui::test_support::fixture_local_time(day, "12:00");
        app.view = View::Day;
        app.active_date = day;
        let mut geometry = timed_drag_geometry("mock-review");
        if let CalendarHitGeometry::Day(timeline) = &mut geometry {
            timeline.event_regions[0].rect = crate::hit_test::ScreenRect::new(10, 12, 20, 2);
        }
        (app, geometry)
    }

    #[tokio::test]
    async fn a_release_on_the_same_slot_is_a_click_even_after_jitter() {
        let (mut app, geometry) = two_hour_event_app().await;
        let _ = app
            .handle_pointer_with_hit_test(primary(12, 13, PointerAction::Press), Some(&geometry));
        let _ =
            app.handle_pointer_with_hit_test(primary(14, 13, PointerAction::Move), Some(&geometry));
        let action = app
            .handle_pointer_with_hit_test(primary(15, 13, PointerAction::Release), Some(&geometry));
        assert!(action.is_none());
        assert!(app.status().is_none());
        assert_eq!(app.drag_session, DragSession::default());
    }

    #[tokio::test]
    async fn a_drop_keeps_the_grabbed_offset_inside_the_event() {
        let (mut app, geometry) = two_hour_event_app().await;
        // The press grabs the second hour of the event, at 11:00.
        let _ = app
            .handle_pointer_with_hit_test(primary(12, 13, PointerAction::Press), Some(&geometry));
        // Row 15 is 13:00. The event starts one hour earlier.
        let Some(UserAction::MoveEvent {
            target: EventMoveTarget::Timed { start, .. },
            ..
        }) = app
            .handle_pointer_with_hit_test(primary(12, 15, PointerAction::Release), Some(&geometry))
        else {
            panic!("a drag to another slot must produce a move intent");
        };
        assert_eq!(start.with_timezone(&ClockZone::Machine).hour(), 12);
    }

    #[tokio::test]
    async fn a_drop_on_the_current_time_moves_nothing() {
        let (mut app, _) = two_hour_event_app().await;
        let origin = CalendarHitTarget::ExistingEvent {
            event_id: "mock-review".into(),
        };
        assert!(app.start_drag_session("mock-review".into(), origin));
        assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
            date: Clock::System.today(),
            minute: 10 * 60,
        }));
        assert!(app.drop_drag_session().is_none());
        assert!(app.status().is_none());
    }

    #[tokio::test]
    async fn a_month_click_on_a_padding_cell_asks_for_the_events_of_the_new_range() {
        let (mut app, _) = app_with_mock_events().await;
        // October 31, 2026 is a padding cell in the November grid.
        let date = NaiveDate::from_ymd_opt(2026, 10, 31).unwrap();
        let event = app
            .snapshot
            .events
            .iter_mut()
            .find(|event| event.id == "mock-review")
            .unwrap();
        event.start = crate::ui::test_support::fixture_local_time(date, "10:00");
        event.end = crate::ui::test_support::fixture_local_time(date, "11:00");
        let id = event.id.clone();
        app.view = View::Month;
        app.active_date = NaiveDate::from_ymd_opt(2026, 11, 15).unwrap();
        let rect = crate::hit_test::ScreenRect::new(10, 10, 20, 1);
        let geometry = CalendarHitGeometry::Month(crate::hit_test::MonthHitGeometry {
            cells: vec![crate::hit_test::CalendarMonthCell { date, rect }],
            event_regions: vec![crate::hit_test::CalendarEventRegion { event_id: id, rect }],
        });
        let range_before = app.view_range();
        let _ = app
            .handle_pointer_with_hit_test(primary(12, 10, PointerAction::Press), Some(&geometry));
        assert_eq!(app.active_date, date);
        assert!(matches!(
            app.range_request_after_pointer(range_before),
            Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
        ));
        assert!(app.range_request_after_pointer(app.view_range()).is_none());
    }

    #[tokio::test]
    async fn the_wheel_does_not_move_the_grid_behind_a_popup() {
        let (mut app, _) = app_with_mock_events().await;
        app.view = View::Day;
        let before = app.timeline_start_minute;
        app.enter_modal(Modal::Help { scroll: 0 });
        let wheel = PointerEvent {
            position: None,
            button: None,
            action: PointerAction::Scroll {
                delta_x: 0,
                delta_y: 1,
            },
        };
        let _ = app.handle_pointer(wheel);
        assert_eq!(app.timeline_start_minute, before);
        app.close_all_modals();
        let _ = app.handle_pointer(wheel);
        assert_ne!(app.timeline_start_minute, before);
    }

    #[tokio::test]
    async fn pointer_press_move_release_only_produces_a_move_intent() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let snapshot = app.snapshot.events.clone();
        let geometry = timed_drag_geometry(&event.id);

        assert!(
            app.handle_pointer_with_hit_test(
                pointer(
                    12,
                    10,
                    PointerAction::Press,
                    Some(crate::input::PointerButton::Primary),
                ),
                Some(&geometry),
            )
            .is_none()
        );
        assert_eq!(app.drag_session.state, DragState::Pressed);
        assert!(
            app.handle_pointer_with_hit_test(
                pointer(12, 17, PointerAction::Move, None),
                Some(&geometry),
            )
            .is_none()
        );
        assert_eq!(app.drag_session.state, DragState::Preview);

        let Some(UserAction::MoveEvent { event_id, target }) = app.handle_pointer_with_hit_test(
            pointer(
                12,
                17,
                PointerAction::Release,
                Some(crate::input::PointerButton::Primary),
            ),
            Some(&geometry),
        ) else {
            panic!("pointer release must create, but not dispatch, a move intent");
        };
        assert_eq!(event_id, event.id);
        let EventMoveTarget::Timed { start, end } = target else {
            panic!("timed pointer target must preserve a timed move");
        };
        assert_eq!(start.with_timezone(&ClockZone::Machine).hour(), 15);
        assert_eq!(end - start, event.end - event.start);
        assert_eq!(app.snapshot.events, snapshot);
        assert_eq!(app.drag_session.state, DragState::Dropped);
    }

    #[tokio::test]
    async fn pointer_drag_ignores_empty_presses_and_cancels_stale_or_all_day_sessions() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let geometry = timed_drag_geometry(&event.id);
        assert!(
            app.handle_pointer_with_hit_test(
                pointer(
                    1,
                    1,
                    PointerAction::Press,
                    Some(crate::input::PointerButton::Primary),
                ),
                Some(&geometry),
            )
            .is_none()
        );
        assert_eq!(app.drag_session, DragSession::default());

        let _ = app.handle_pointer_with_hit_test(
            pointer(
                12,
                10,
                PointerAction::Press,
                Some(crate::input::PointerButton::Primary),
            ),
            Some(&geometry),
        );
        app.snapshot.events.clear();
        let _ = app.handle_pointer_with_hit_test(
            pointer(12, 17, PointerAction::Move, None),
            Some(&geometry),
        );
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Event no longer exists")
        );
        let _ = app.handle_pointer_with_hit_test(PointerEvent::cancel(), Some(&geometry));
        assert_eq!(app.drag_session, DragSession::default());

        let (mut app, _) = app_with_mock_events().await;
        let start = Clock::System.today();
        let mut all_day = app.snapshot.events[0].clone();
        all_day.id = "pointer-all-day".into();
        all_day.calendar_id = "personal".into();
        all_day.all_day = true;
        all_day.all_day_start_date = Some(start);
        all_day.all_day_end_date_exclusive = Some(start + Duration::days(2));
        all_day.recurrence.clear();
        all_day.has_recurrence = false;
        app.snapshot.events = vec![all_day.clone()];
        app.view = View::Day;
        app.active_date = start;
        let geometry = CalendarHitGeometry::Day(crate::hit_test::TimelineHitGeometry {
            day_columns: vec![
                crate::hit_test::CalendarDayColumn {
                    date: start,
                    rect: crate::hit_test::ScreenRect::new(10, 2, 10, 10),
                },
                crate::hit_test::CalendarDayColumn {
                    date: start + Duration::days(1),
                    rect: crate::hit_test::ScreenRect::new(20, 2, 10, 10),
                },
            ],
            all_day_area: Some(crate::hit_test::ScreenRect::new(10, 4, 20, 1)),
            timed_area: crate::hit_test::ScreenRect::new(10, 5, 20, 7),
            viewport: crate::layout::TimelineViewport {
                start_minute: 8 * 60,
                minutes_per_row: 60,
                rows: 7,
            },
            event_regions: vec![crate::hit_test::CalendarEventRegion {
                event_id: all_day.id.clone(),
                rect: crate::hit_test::ScreenRect::new(10, 4, 5, 1),
            }],
        });
        let _ = app.handle_pointer_with_hit_test(
            pointer(
                12,
                4,
                PointerAction::Press,
                Some(crate::input::PointerButton::Primary),
            ),
            Some(&geometry),
        );
        let Some(UserAction::MoveEvent {
            target:
                EventMoveTarget::AllDay {
                    start_date,
                    end_date_exclusive,
                },
            ..
        }) = app.handle_pointer_with_hit_test(
            pointer(
                20,
                4,
                PointerAction::Release,
                Some(crate::input::PointerButton::Primary),
            ),
            Some(&geometry),
        )
        else {
            panic!("all-day pointer release must preserve a calendar-date move intent");
        };
        assert_eq!(start_date, start + Duration::days(1));
        assert_eq!(end_date_exclusive, start + Duration::days(3));
    }

    #[tokio::test]
    async fn dispatched_pointer_timed_move_reuses_the_existing_update_workflow() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let snapshot = app.snapshot.events.clone();
        let geometry = timed_drag_geometry(&event.id);
        let _ = app.handle_pointer_with_hit_test(
            pointer(
                12,
                10,
                PointerAction::Press,
                Some(crate::input::PointerButton::Primary),
            ),
            Some(&geometry),
        );
        let action = app
            .handle_pointer_with_hit_test(
                pointer(
                    12,
                    17,
                    PointerAction::Release,
                    Some(crate::input::PointerButton::Primary),
                ),
                Some(&geometry),
            )
            .expect("valid pointer release must produce a move action");
        app.cancel_drag_session();
        let Some(AppCommand::Event(EventMutation::Update {
            event: draft,
            span,
            recurrence_scope: scope,
            alarms,
            time_mutation: mutation,
        })) = app.execute_action(action)
        else {
            panic!("pointer move must enter the existing update workflow");
        };
        assert_eq!(span, EventSpan::ThisEvent);
        assert_eq!(scope, None);
        assert_eq!(alarms, AlarmMutation::Preserve);
        assert_eq!(mutation, EventTimeMutation::ReplaceLegacy);
        assert_eq!(
            draft
                .time
                .as_timed_range()
                .map(|(start, _)| start.with_timezone(&ClockZone::Machine).hour()),
            Some(15)
        );
        assert_eq!(app.drag_session, DragSession::default());
        assert_eq!(app.snapshot.events, snapshot, "no optimistic pointer move");

        app.apply_update(WorkerUpdate::Error("simulated move failure".into()));
        assert_eq!(app.drag_session, DragSession::default());
        assert_eq!(app.snapshot.events, snapshot);
    }

    #[tokio::test]
    async fn keyboard_and_pointer_moves_dispatch_the_same_typed_update() {
        let (mut keyboard, _) = app_with_mock_events().await;
        keyboard.config.event.move_step_minutes = 60;
        keyboard.selected_event = 1;
        let Some(AppCommand::Event(EventMutation::Update {
            event: keyboard_draft,
            span: keyboard_span,
            recurrence_scope: keyboard_scope,
            alarms: keyboard_alarms,
            time_mutation: keyboard_time_mutation,
        })) = keyboard.handle_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::ALT))
        else {
            panic!("keyboard move must enter the shared update workflow");
        };

        let (mut pointer_app, _) = app_with_mock_events().await;
        let event = pointer_app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let geometry = timed_drag_geometry(&event.id);
        let _ = pointer_app.handle_pointer_with_hit_test(
            pointer(
                12,
                10,
                PointerAction::Press,
                Some(crate::input::PointerButton::Primary),
            ),
            Some(&geometry),
        );
        let action = pointer_app
            .handle_pointer_with_hit_test(
                pointer(
                    12,
                    16,
                    PointerAction::Release,
                    Some(crate::input::PointerButton::Primary),
                ),
                Some(&geometry),
            )
            .expect("pointer release must produce the same 60-minute move intent");
        pointer_app.cancel_drag_session();
        let Some(AppCommand::Event(EventMutation::Update {
            event: pointer_draft,
            span: pointer_span,
            recurrence_scope: pointer_scope,
            alarms: pointer_alarms,
            time_mutation: pointer_time_mutation,
        })) = pointer_app.execute_action(action)
        else {
            panic!("pointer move must enter the shared update workflow");
        };

        assert_eq!(pointer_draft, keyboard_draft);
        assert_eq!(pointer_span, keyboard_span);
        assert_eq!(pointer_scope, keyboard_scope);
        assert_eq!(pointer_alarms, keyboard_alarms);
        assert_eq!(pointer_time_mutation, keyboard_time_mutation);
    }

    #[tokio::test]
    async fn dispatched_pointer_all_day_and_recurring_moves_preserve_existing_safety() {
        let (mut app, _) = app_with_mock_events().await;
        let start = Clock::System.today();
        let mut all_day = app.snapshot.events[0].clone();
        all_day.id = "dispatch-all-day".into();
        all_day.calendar_id = "personal".into();
        all_day.all_day = true;
        all_day.all_day_start_date = Some(start);
        all_day.all_day_end_date_exclusive = Some(start + Duration::days(2));
        all_day.recurrence.clear();
        all_day.has_recurrence = false;
        app.snapshot.events = vec![all_day.clone()];
        app.view = View::Day;
        app.active_date = start;
        let geometry = CalendarHitGeometry::Day(crate::hit_test::TimelineHitGeometry {
            day_columns: vec![
                crate::hit_test::CalendarDayColumn {
                    date: start,
                    rect: crate::hit_test::ScreenRect::new(10, 2, 10, 10),
                },
                crate::hit_test::CalendarDayColumn {
                    date: start + Duration::days(1),
                    rect: crate::hit_test::ScreenRect::new(20, 2, 10, 10),
                },
            ],
            all_day_area: Some(crate::hit_test::ScreenRect::new(10, 4, 20, 1)),
            timed_area: crate::hit_test::ScreenRect::new(10, 5, 20, 7),
            viewport: crate::layout::TimelineViewport {
                start_minute: 8 * 60,
                minutes_per_row: 60,
                rows: 7,
            },
            event_regions: vec![crate::hit_test::CalendarEventRegion {
                event_id: all_day.id.clone(),
                rect: crate::hit_test::ScreenRect::new(10, 4, 5, 1),
            }],
        });
        let _ = app.handle_pointer_with_hit_test(
            pointer(
                12,
                4,
                PointerAction::Press,
                Some(crate::input::PointerButton::Primary),
            ),
            Some(&geometry),
        );
        let action = app
            .handle_pointer_with_hit_test(
                pointer(
                    20,
                    4,
                    PointerAction::Release,
                    Some(crate::input::PointerButton::Primary),
                ),
                Some(&geometry),
            )
            .unwrap();
        app.cancel_drag_session();
        let Some(AppCommand::Event(EventMutation::Update {
            time_mutation:
                EventTimeMutation::ReplaceAllDay {
                    start_date,
                    end_date_exclusive,
                },
            ..
        })) = app.execute_action(action)
        else {
            panic!("all-day pointer move must use the existing typed update");
        };
        assert_eq!(start_date, start + Duration::days(1));
        assert_eq!(end_date_exclusive, start + Duration::days(3));

        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-standup")
            .unwrap()
            .clone();
        let geometry = timed_drag_geometry(&event.id);
        let _ = app.handle_pointer_with_hit_test(
            pointer(
                12,
                10,
                PointerAction::Press,
                Some(crate::input::PointerButton::Primary),
            ),
            Some(&geometry),
        );
        let action = app
            .handle_pointer_with_hit_test(
                pointer(
                    12,
                    17,
                    PointerAction::Release,
                    Some(crate::input::PointerButton::Primary),
                ),
                Some(&geometry),
            )
            .unwrap();
        app.cancel_drag_session();
        assert!(app.execute_action(action).is_none());
        assert_eq!(app.mode(), Mode::RecurringEditScope);
    }

    #[tokio::test]
    async fn pointer_press_rejects_a_read_only_calendar_without_a_drag_session() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        app.snapshot
            .calendars
            .iter_mut()
            .find(|calendar| calendar.id == event.calendar_id)
            .unwrap()
            .is_writable = false;
        let geometry = timed_drag_geometry(&event.id);
        assert!(
            app.handle_pointer_with_hit_test(
                pointer(
                    12,
                    10,
                    PointerAction::Press,
                    Some(crate::input::PointerButton::Primary),
                ),
                Some(&geometry),
            )
            .is_none()
        );
        // The press selects the event and shows no error.
        assert!(app.status().is_none());
        // A release on the press target is a click.
        let _ = app.handle_pointer_with_hit_test(
            pointer(
                13,
                10,
                PointerAction::Release,
                Some(crate::input::PointerButton::Primary),
            ),
            Some(&geometry),
        );
        assert_eq!(app.drag_session, DragSession::default());
        assert!(app.status().is_none());
        // A drag away from the press target shows the error.
        let _ = app.handle_pointer_with_hit_test(
            pointer(
                12,
                10,
                PointerAction::Press,
                Some(crate::input::PointerButton::Primary),
            ),
            Some(&geometry),
        );
        let released = app.handle_pointer_with_hit_test(
            pointer(
                12,
                17,
                PointerAction::Release,
                Some(crate::input::PointerButton::Primary),
            ),
            Some(&geometry),
        );
        assert!(released.is_none());
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("This calendar is read-only")
        );
    }

    #[tokio::test]
    async fn move_action_preserves_timed_duration_and_records_the_typed_update() {
        let (mut app, backend) = app_with_mock_events().await;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let target = EventMoveTarget::Timed {
            start: event.start + Duration::hours(3),
            end: event.end + Duration::hours(3),
        };
        let Some(AppCommand::Event(EventMutation::Update {
            event: draft,
            span,
            recurrence_scope: scope,
            alarms,
            time_mutation: mutation,
        })) = app.execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target,
        })
        else {
            panic!("timed movement must produce an update request");
        };
        assert_eq!(
            draft.time.as_timed_range(),
            Some((
                event.start + Duration::hours(3),
                event.end + Duration::hours(3)
            ))
        );
        assert_eq!(span, EventSpan::ThisEvent);
        assert_eq!(scope, None);
        assert_eq!(alarms, AlarmMutation::Preserve);
        assert_eq!(mutation, EventTimeMutation::ReplaceLegacy);

        backend
            .update_event(draft, span, alarms, mutation)
            .await
            .unwrap();
        assert_eq!(
            backend
                .last_updated_time()
                .and_then(|time| time.as_timed_range()),
            Some((
                event.start + Duration::hours(3),
                event.end + Duration::hours(3)
            ))
        );
    }

    #[tokio::test]
    async fn move_action_rejects_legacy_read_only_and_stale_events() {
        let (mut app, _) = app_with_mock_events().await;
        let legacy = Event {
            all_day: true,
            all_day_start_date: None,
            all_day_end_date_exclusive: None,
            ..app.snapshot.events[1].clone()
        };
        app.snapshot.events = vec![legacy.clone()];
        app.execute_action(UserAction::MoveEvent {
            event_id: legacy.id.clone(),
            target: EventMoveTarget::AllDay {
                start_date: NaiveDate::from_ymd_opt(2026, 9, 12).unwrap(),
                end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
            },
        });
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Legacy all-day events must be refreshed before moving")
        );

        let (mut app, _) = app_with_mock_events().await;
        app.snapshot
            .calendars
            .iter_mut()
            .find(|calendar| calendar.id == "work")
            .unwrap()
            .is_writable = false;
        let event = app.snapshot.events[1].clone();
        app.execute_action(UserAction::MoveEvent {
            event_id: event.id,
            target: EventMoveTarget::Timed {
                start: event.start + Duration::hours(1),
                end: event.end + Duration::hours(1),
            },
        });
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("This calendar is read-only")
        );

        app.execute_action(UserAction::MoveEvent {
            event_id: "removed-event".into(),
            target: EventMoveTarget::Timed {
                start: Utc::now(),
                end: Utc::now() + Duration::hours(1),
            },
        });
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Event no longer exists")
        );
    }

    #[tokio::test]
    async fn recurring_move_requires_and_uses_an_explicit_scope() {
        let (mut app, _) = app_with_mock_events().await;
        let event = app.snapshot.events[0].clone();
        app.execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target: EventMoveTarget::Timed {
                start: event.start + Duration::hours(2),
                end: event.end + Duration::hours(2),
            },
        });
        assert_eq!(app.mode(), Mode::RecurringEditScope);
        let Some(AppCommand::Event(EventMutation::Update {
            span,
            recurrence_scope: scope,
            ..
        })) = app.handle_key(key('2'))
        else {
            panic!("future recurring move must produce an update request");
        };
        assert_eq!(span, EventSpan::FutureEvents);
        assert_eq!(scope, Some(RecurrenceMutationScope::FutureEvents));
    }

    #[tokio::test]
    async fn all_day_move_of_an_event_without_a_valid_interval_reports_it() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        // The provider sends `end == start`, but trusted calendar dates.
        let event: Event = serde_json::from_value(serde_json::json!({
            "id": "empty-interval-event",
            "calendarId": "personal",
            "title": "Broken holiday",
            "start": "2026-09-10T00:00:00Z",
            "end": "2026-09-10T00:00:00Z",
            "allDay": true,
            "allDayStartDate": "2026-09-10",
            "allDayEndDateExclusive": "2026-09-11",
        }))
        .unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events: vec![event],
                ..Snapshot::default()
            },
        );
        app.view = View::Day;
        app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        let command = app.execute_action(UserAction::MoveEvent {
            event_id: "empty-interval-event".into(),
            target: EventMoveTarget::AllDay {
                start_date: NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
                end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 12).unwrap(),
            },
        });
        assert!(command.is_none());
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("This event has no valid time interval")
        );
    }
}
