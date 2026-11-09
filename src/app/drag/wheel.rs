//! The wheel on the grid and on the popups.

use crate::{
    app::App,
    input::{PointerAction, PointerEvent},
};

impl App {
    /// Scrolls the time grid of the day levels and the Fortnight. The other levels move the
    /// selection.
    pub(super) fn handle_pointer_navigation(&mut self, pointer: PointerEvent) {
        match pointer.action {
            PointerAction::Scroll { delta_y, .. } if delta_y > 0 && self.zoom.has_time_grid() => {
                self.scroll_timeline(60);
            }
            PointerAction::Scroll { delta_y, .. } if delta_y < 0 && self.zoom.has_time_grid() => {
                self.scroll_timeline(-60);
            }
            // The Year and the Years level draw no events, so the wheel selects none there.
            PointerAction::Scroll { .. } if !self.zoom.shows_events() => {}
            PointerAction::Scroll { delta_y, .. } if delta_y > 0 => self.move_selection(1),
            PointerAction::Scroll { delta_y, .. } if delta_y < 0 => self.move_selection(-1),
            _ => {}
        }
    }

    /// Scrolls the Details or Help popup by one key step. Other popups ignore the wheel.
    pub(super) fn scroll_popup_with_wheel(&mut self, pointer: PointerEvent) {
        let PointerAction::Scroll { delta_y, .. } = pointer.action else {
            return;
        };
        if delta_y > 0 {
            self.scroll_modal(|scroll| scroll.saturating_add(1));
        } else if delta_y < 0 {
            self.scroll_modal(|scroll| scroll.saturating_sub(1));
        }
    }
}
