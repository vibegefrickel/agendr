//! The pointer press, move and release on the calendar grid.

use crate::layout::time_of_minute;
use crate::{
    app::{AgendaAnchor, App, Mode, action::UserAction, drag::DragState},
    hit_test::{CalendarHitGeometry, CalendarHitTarget},
    input::{PointerAction, PointerButton, PointerEvent, PointerPosition},
};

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
        if matches!(
            pointer.action,
            PointerAction::Press | PointerAction::Scroll { .. }
        ) {
            // A click or the wheel ends a waiting `g`, like any key that is no go key.
            self.pending_prefix = None;
        }
        match pointer.action {
            PointerAction::Press if pointer.button == Some(PointerButton::Primary) => {
                let position = pointer.position?;
                let geometry = geometry?;
                if let CalendarHitGeometry::CalendarManager(manager) = geometry {
                    return self.press_calendar_manager(&manager.hit_test(position.x, position.y));
                }
                self.press_event(position, geometry);
                None
            }
            PointerAction::Move if self.drag_session.event_id.is_some() => {
                if let Some(target) = Self::drop_target_under(pointer.position, geometry) {
                    self.move_drag(target);
                }
                None
            }
            PointerAction::Release if self.drag_session.event_id.is_some() => {
                self.release_drag(Self::drop_target_under(pointer.position, geometry))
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

    /// Selects a calendar row, shows or hides the selected one, or moves the focus to the
    /// details pane.
    fn press_calendar_manager(&mut self, target: &CalendarHitTarget) -> Option<UserAction> {
        match target {
            CalendarHitTarget::CalendarRow { index } if self.click_calendar(*index) => {
                Some(UserAction::ToggleSelectedCalendar)
            }
            CalendarHitTarget::CalendarDetails if self.mode() == Mode::CalendarManager => {
                self.focus_calendar_details();
                None
            }
            _ => None,
        }
    }

    /// Gives the drop target under the pointer. Without a position or a geometry, there is none.
    fn drop_target_under(
        position: Option<PointerPosition>,
        geometry: Option<&CalendarHitGeometry>,
    ) -> Option<CalendarHitTarget> {
        let position = position?;
        Some(geometry?.drop_hit_test(position.x, position.y))
    }

    /// Previews the drag on `target`. A press stays a click while the pointer stays on the
    /// press target.
    fn move_drag(&mut self, target: CalendarHitTarget) {
        if self.drag_session.state == DragState::Pressed
            && self.drag_session.press_target.as_ref() == Some(&target)
        {
            return;
        }
        self.update_drag_preview(target);
    }

    /// Ends the drag on a release. A release on the press target is a selection, not a drop.
    fn release_drag(&mut self, target: Option<CalendarHitTarget>) -> Option<UserAction> {
        if let Some(target) = target {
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

    /// Selects the event under a press and starts a drag session on it.
    fn press_event(&mut self, position: PointerPosition, geometry: &CalendarHitGeometry) {
        let target = geometry.hit_test(position.x, position.y);
        // A Year cell holds no events. A click on it selects its date. A click on a Years cell
        // opens the Year level on the date of the cell.
        match (geometry, &target) {
            (CalendarHitGeometry::Year(_), CalendarHitTarget::EmptyCalendarCell { date }) => {
                self.select_date(*date);
                return;
            }
            (CalendarHitGeometry::Years(_), CalendarHitTarget::EmptyCalendarCell { date }) => {
                self.open_year(*date);
                return;
            }
            _ => {}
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
        // drag error appears only after the pointer leaves the press target.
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

    /// Ends a press that was a click. A deferred cell date becomes the active date, and the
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

    /// Measures where the press grabbed a timed event, so that a drop keeps the grip.
    pub(super) fn grab_offset_minutes(&self, event_id: &str, press: &CalendarHitTarget) -> i64 {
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
        let Some(time) = time_of_minute(*minute) else {
            return 0;
        };
        let start = event.start.to_zoned_datetime(self.clock.zone()).datetime();
        let grabbed = date.to_datetime(time).duration_since(start).as_mins();
        let last_minute = event
            .end
            .duration_since(event.start)
            .as_mins()
            .saturating_sub(1);
        grabbed.clamp(0, last_minute.max(0))
    }

    /// Measures on which day a Month cell or an all-day lane press grabbed a multi-day event, so
    /// that a drop keeps it.
    pub(super) fn grab_offset_days(&self, event_id: &str, press: &CalendarHitTarget) -> i64 {
        let (CalendarHitTarget::EmptyCalendarCell { date } | CalendarHitTarget::AllDayRow { date }) =
            press
        else {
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
            || event.start.to_zoned_datetime(zone.clone()).date(),
            |(start_date, _)| start_date,
        );
        i64::from((*date - first_date).get_days()).max(0)
    }
}
