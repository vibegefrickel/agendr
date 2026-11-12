//! The pointer input and the drag session that moves an event.

use crate::hit_test::CalendarHitTarget;
use chrono::{DateTime, NaiveDate, Utc};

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
/// A completed session gives `UserAction::MoveEvent`. The dispatcher makes sure that the move
/// is valid and runs it.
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
    /// Gives the text for the status line. A drag shows its errors nowhere else.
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
    /// Starts a new session on a press. Nothing of an older session stays.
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

    /// Records the target under the pointer. Only a valid target shows a preview.
    fn update(&mut self, target: CalendarHitTarget, preview_is_valid: bool) {
        self.current_target = Some(target);
        self.state = if preview_is_valid {
            DragState::Preview
        } else {
            DragState::Dragging
        };
    }

    /// Drops the session, so that no later release gives a drop.
    fn cancel(&mut self) {
        *self = Self::default();
    }
}

mod pointer;
mod session;
mod target;
mod wheel;

#[cfg(test)]
mod tests;
