//! The drag session: its start, its preview, its drop and its checks.

use crate::{
    app::{
        App,
        action::UserAction,
        drag::{DragPreview, DragSessionError, DragState, EventMoveTarget},
    },
    hit_test::CalendarHitTarget,
    model::Event,
};

impl App {
    /// Starts a drag session on a writable visible event. The session records no change and
    /// calls no backend. The drop makes sure again that the event can move.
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
        let valid = self.session_move_target(&event, &target).is_ok();
        self.drag_session.update(target, valid);
        valid
    }

    /// Ends the drag without a change to the app or to the event.
    pub fn cancel_drag_session(&mut self) {
        self.drag_session.cancel();
    }

    /// Gives the render data of the current valid preview for the tests. The frame reads its
    /// preview from `FrameView`, so that no draw computes it a second time.
    #[cfg(test)]
    pub fn drag_preview(&self) -> Option<DragPreview> {
        self.drag_preview_among(&self.visible_events())
    }

    /// Gives the drag preview from the visible events that the frame already has, so that one
    /// frame filters the events only once.
    pub(crate) fn drag_preview_among(&self, visible: &[&Event]) -> Option<DragPreview> {
        #[cfg(test)]
        crate::app::frame::count_work(crate::app::frame::FrameWork::DragPreview);
        if self.drag_session.state != DragState::Preview {
            return None;
        }
        let event_id = self.drag_session.event_id.as_ref()?;
        let current_target = self.drag_session.current_target.clone()?;
        let event = movable_event_among(self, visible, event_id).ok()?;
        let target = self.session_move_target(event, &current_target).ok()?;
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
        let target = match self.session_move_target(&event, &target) {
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

    /// Reports a drag error through `set_error`, the one writer of the status line.
    fn set_drag_error(&mut self, error: DragSessionError) {
        self.set_error(error.message());
    }

    /// Gives the move target of `target` with the grab offsets of the session.
    fn session_move_target(
        &self,
        event: &Event,
        target: &CalendarHitTarget,
    ) -> Result<EventMoveTarget, DragSessionError> {
        Self::drag_move_target(
            &self.clock.zone(),
            event,
            target,
            self.drag_session.grab_offset_minutes,
            self.drag_session.grab_offset_days,
        )
    }

    /// Finds the dragged event and makes sure that a drag can move it. A failure sets the error.
    fn drag_event(&mut self, event_id: &str) -> Result<Event, DragSessionError> {
        self.movable_drag_event(event_id)
            .cloned()
            .inspect_err(|error| self.set_drag_error(*error))
    }

    /// Finds the dragged event among the visible events and makes sure that a drag can move it.
    fn movable_drag_event(&self, event_id: &str) -> Result<&Event, DragSessionError> {
        movable_event_among(self, &self.visible_events(), event_id)
    }
}

/// Finds the dragged event in a visible list and makes sure that a drag can move it.
fn movable_event_among<'app>(
    app: &App,
    visible: &[&'app Event],
    event_id: &str,
) -> Result<&'app Event, DragSessionError> {
    let event = visible
        .iter()
        .copied()
        .find(|event| event.id == event_id)
        .ok_or(DragSessionError::StaleEvent)?;
    if !app
        .calendar(&event.calendar_id)
        .is_some_and(|calendar| calendar.is_writable)
    {
        return Err(DragSessionError::ReadOnlyCalendar);
    }
    if event.all_day && event.all_day_date_range().is_none() {
        return Err(DragSessionError::LegacyAllDay);
    }
    Ok(event)
}
