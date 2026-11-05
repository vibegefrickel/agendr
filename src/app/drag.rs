//! The pointer input and the drag session that moves an event.

use crate::{
    app::{
        AgendaAnchor, App, AppCommand, ClockZone, Modal, Zoom, action::UserAction,
        move_event::shift_local_days, worker::WorkerCommand,
    },
    hit_test::{CalendarHitGeometry, CalendarHitTarget},
    input::{PointerAction, PointerButton, PointerEvent, PointerPosition},
    model::Event,
};
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone, Utc};

/// The new time of a moved event. A timed target holds instants. An all-day target holds
/// floating calendar dates with an exclusive end.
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

/// The phase of a drag session. It records what the preview shows, not the pointer gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DragState {
    #[default]
    Idle,
    Pressed,
    Dragging,
    Preview,
    Dropped,
}

/// The UI state of a prospective event move. It never calls the backend or changes an event.
/// A completed session gives `UserAction::MoveEvent`, and the dispatcher checks and runs it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct DragSession {
    pub event_id: Option<String>,
    pub origin: Option<CalendarHitTarget>,
    pub current_target: Option<CalendarHitTarget>,
    /// The drop target under the press. A release on the same target is a click, not a drop.
    pub press_target: Option<CalendarHitTarget>,
    /// The minutes between the event start and the grabbed slot. A drop keeps this offset.
    pub grab_offset_minutes: i64,
    /// The days between the first day of the event and the grabbed Month cell. A Month drop
    /// keeps this offset.
    pub grab_offset_days: i64,
    /// The cell date of a press that moves the grid to another range. Only a click applies it
    /// on the release, so that a drag keeps the geometry under the pointer.
    pub deferred_active_date: Option<NaiveDate>,
    pub state: DragState,
}

/// The render data of a valid drag preview. A timed preview holds instants. An all-day
/// preview holds calendar dates only.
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

impl DragPreview {
    /// Gives the title for the ghost label of each view.
    pub fn title(&self) -> &str {
        match self {
            Self::Timed { title, .. } | Self::AllDay { title, .. } => title,
        }
    }

    /// Tells whether a drop moves the event. A drag back to the start needs no ghost, because
    /// the event itself marks that place.
    pub fn moves_event(&self) -> bool {
        match self {
            Self::Timed {
                original_start,
                original_end,
                proposed_start,
                proposed_end,
                ..
            } => (original_start, original_end) != (proposed_start, proposed_end),
            Self::AllDay {
                original_start_date,
                original_end_date_exclusive,
                proposed_start_date,
                proposed_end_date_exclusive,
                ..
            } => {
                (original_start_date, original_end_date_exclusive)
                    != (proposed_start_date, proposed_end_date_exclusive)
            }
        }
    }
}

/// The reason why a drag cannot start, continue or drop.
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

impl DragSession {
    fn start(&mut self, event_id: String, origin: CalendarHitTarget) {
        self.event_id = Some(event_id);
        self.origin = Some(origin);
        self.current_target = None;
        self.press_target = None;
        self.grab_offset_minutes = 0;
        self.grab_offset_days = 0;
        self.deferred_active_date = None;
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
    /// Handles a pointer event without the calendar geometry. A press then starts no drag.
    pub fn handle_pointer(&mut self, pointer: PointerEvent) -> Option<UserAction> {
        self.handle_pointer_with_hit_test(pointer, None)
    }

    /// Starts, previews and ends a drag on the calendar geometry. A release gives a move
    /// intent, and the caller dispatches it.
    pub fn handle_pointer_with_hit_test(
        &mut self,
        pointer: PointerEvent,
        geometry: Option<&CalendarHitGeometry>,
    ) -> Option<UserAction> {
        match pointer.action {
            PointerAction::Press if pointer.button == Some(PointerButton::Primary) => {
                let position = pointer.position?;
                self.press_event(position, geometry?);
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
                        self.finish_click();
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
                if self.popup_is_open() {
                    self.scroll_popup_with_wheel(pointer);
                } else {
                    self.handle_pointer_navigation(pointer);
                }
                None
            }
        }
    }

    /// Selects the event under a press and starts a drag session on it.
    fn press_event(&mut self, position: PointerPosition, geometry: &CalendarHitGeometry) {
        let target = geometry.hit_test(position.x, position.y);
        // A Year cell holds no events. A click on it selects its date.
        if let (CalendarHitGeometry::Year(_), CalendarHitTarget::EmptyCalendarCell { date }) =
            (geometry, &target)
        {
            self.select_date(*date);
            return;
        }
        let CalendarHitTarget::ExistingEvent { event_id } = target else {
            return;
        };
        // A grid event on another day needs that day as the active date.
        // Otherwise `selected_event_ref` filters the event out.
        // The click keeps the shown Fortnight, so that a day in the lower grid moves no grid.
        self.follow_fortnight();
        let previous_date = self.active_date;
        let previous_range = self.view_date_range();
        let mut deferred_date = None;
        if let Some(date) = geometry.day_cell_date(position.x, position.y) {
            self.active_date = date;
            // A new range moves every cell under the pointer. The date waits for a click.
            if self.view_date_range() != previous_range {
                deferred_date = Some(date);
                self.active_date = previous_date;
            }
        }
        // The pointer and the keys select the same occurrence before a drag starts.
        self.agenda_anchor = AgendaAnchor::Selection;
        if !self.select_visible_event_id(&event_id) {
            self.active_date = previous_date;
            deferred_date = None;
        }
        // The session starts without a check. A click on a read-only event is a selection. The
        // drag error appears only when the pointer leaves the press target.
        let press_target = geometry.drop_hit_test(position.x, position.y);
        let grab_offset = self.grab_offset_minutes(&event_id, &press_target);
        let grab_offset_days = self.grab_offset_days(&event_id, &press_target);
        self.drag_session.start(
            event_id.clone(),
            CalendarHitTarget::ExistingEvent { event_id },
        );
        self.drag_session.press_target = Some(press_target);
        self.drag_session.grab_offset_minutes = grab_offset;
        self.drag_session.grab_offset_days = grab_offset_days;
        self.drag_session.deferred_active_date = deferred_date;
    }

    /// Ends a press that was a click. A deferred cell date becomes the active date now, and the
    /// clicked event stays selected in the new range.
    fn finish_click(&mut self) {
        let deferred = self.drag_session.deferred_active_date;
        let event_id = self.drag_session.event_id.clone();
        self.cancel_drag_session();
        if let (Some(date), Some(event_id)) = (deferred, event_id) {
            self.active_date = date;
            if !self.select_visible_event_id(&event_id) {
                self.clear_event_selection();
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

    /// Asks for the events of the new range when a click or a resize moved the visible range.
    pub fn range_request_after_change(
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

    /// Measures on which day a Month press grabbed a multi-day event, so that a drop keeps it.
    fn grab_offset_days(&self, event_id: &str, press: &CalendarHitTarget) -> i64 {
        let CalendarHitTarget::EmptyCalendarCell { date } = press else {
            return 0;
        };
        let zone = self.clock.zone();
        let Some(event) = self
            .visible_events()
            .into_iter()
            .find(|event| event.id == event_id && event.occurs_on_in(&zone, *date))
        else {
            return 0;
        };
        let first_date = event.all_day_date_range().map_or_else(
            || event.start.with_timezone(&zone).date_naive(),
            |(start_date, _)| start_date,
        );
        date.signed_duration_since(first_date).num_days().max(0)
    }

    /// Scrolls the time grid of the day levels and the Fortnight. The other levels move the
    /// selection.
    fn handle_pointer_navigation(&mut self, pointer: PointerEvent) {
        match pointer.action {
            PointerAction::Scroll { delta_y, .. } if delta_y > 0 && self.zoom.has_time_grid() => {
                self.scroll_timeline(60);
            }
            PointerAction::Scroll { delta_y, .. } if delta_y < 0 && self.zoom.has_time_grid() => {
                self.scroll_timeline(-60);
            }
            // The Year level draws no events, so the wheel selects none there.
            PointerAction::Scroll { .. } if self.zoom == Zoom::Year => {}
            PointerAction::Scroll { delta_y, .. } if delta_y > 0 => self.move_selection(1),
            PointerAction::Scroll { delta_y, .. } if delta_y < 0 => self.move_selection(-1),
            _ => {}
        }
    }

    /// Scrolls the Details or Help popup by one key step. Other popups ignore the wheel.
    fn scroll_popup_with_wheel(&mut self, pointer: PointerEvent) {
        let PointerAction::Scroll { delta_y, .. } = pointer.action else {
            return;
        };
        if delta_y > 0 {
            self.scroll_modal(|scroll| scroll.saturating_add(1));
        } else if delta_y < 0 {
            self.scroll_modal(|scroll| scroll.saturating_sub(1));
        }
    }

    /// Starts a drag session on a writable visible event. The session records no change and
    /// calls no backend. The drop checks the event again.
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

    /// Moves the drag to `target`. An invalid target shows as a drag without a preview, and
    /// it never gives a move intent.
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
            self.drag_session.grab_offset_days,
        )
        .is_ok();
        self.drag_session.update(target, valid);
        valid
    }

    /// Ends the drag without a change to the app or to the event.
    pub fn cancel_drag_session(&mut self) {
        self.drag_session.cancel();
    }

    /// Gives the render data of the current valid preview. It changes no state.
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
            self.drag_session.grab_offset_days,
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

    /// Turns the current valid preview into a move intent. The caller dispatches it, so that a
    /// drop and a key move take one path.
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
            self.drag_session.grab_offset_days,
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

    /// Finds the dragged event and checks that a drag can move it. A failure sets the error.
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

    /// Gives the move target under the pointer. A timed drop on a slot keeps the grabbed offset.
    /// A drop on a Month cell keeps the grabbed day, and a timed one keeps the local start time.
    fn drag_move_target(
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

#[cfg(test)]
mod tests;
