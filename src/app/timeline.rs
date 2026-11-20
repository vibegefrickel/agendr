//! The scroll position of the time grid of the day levels and the Fortnight.

use crate::{
    app::{App, Zoom},
    config::clock_minute,
    layout::minute_of_day,
};

/// The owner of the time grid position. Only a navigation sets the automatic
/// position, so that a redraw never takes the position away from a manual scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimelineViewportOwner {
    /// The app sets the position from the active date and the time of day.
    #[default]
    Auto,
    /// The user scrolled, so the app keeps the position.
    Manual,
}

impl App {
    /// Scrolls the timeline by minutes. A manual scroll keeps its position until the date
    /// changes.
    pub fn scroll_timeline(&mut self, delta: i32) {
        let next = (i32::from(self.timeline_start_minute) + delta).clamp(0, 24 * 60 - 60);
        self.timeline_start_minute = u16::try_from(next).unwrap_or_default();
        self.timeline_viewport_owner = TimelineViewportOwner::Manual;
    }

    /// Moves the shown Fortnight to the active date after a navigation. If the shown days
    /// change, it gives the timeline position back to the automatic position. A move inside the
    /// shown Fortnight keeps a manual scroll.
    pub(super) fn reset_timeline_viewport_if_needed(&mut self) {
        let fortnight_moved = self.follow_fortnight();
        let days_changed = match self.zoom {
            Zoom::Days(_) => true,
            Zoom::Fortnight => fortnight_moved,
            Zoom::Agenda | Zoom::Month | Zoom::Year | Zoom::Years => false,
        };
        if days_changed {
            self.reset_timeline_viewport();
        }
    }

    /// Gives the time grid back to the automatic position, because it shows other days.
    pub(super) const fn reset_timeline_viewport(&mut self) {
        if self.zoom.has_time_grid() {
            self.timeline_viewport_owner = TimelineViewportOwner::Auto;
        }
    }

    /// Puts the automatic time grid viewport at the configured day start, like "Day starts at"
    /// in Calendar.app. A manual scroll keeps its position until the date changes.
    pub fn refresh_auto_timeline_viewport(&mut self) {
        if self.timeline_viewport_owner == TimelineViewportOwner::Auto && self.zoom.has_time_grid()
        {
            self.timeline_start_minute = self.config.timeline.day_start_minute();
        }
    }

    /// Gives the start minute of a new event. A selected timed event on the active date gives
    /// its start. Else today gives the rounded current time. Else the configured default start
    /// applies.
    pub fn suggested_start_minute(&self) -> u16 {
        let zone = self.clock.zone();
        self.selected_event_ref()
            .filter(|event| {
                !event.all_day
                    && event.start.to_zoned_datetime(zone.clone()).date() == self.active_date
            })
            .map_or_else(
                || {
                    let now = self.clock.zoned_now();
                    if self.active_date == now.date() {
                        round_minute(
                            u16::try_from(minute_of_day(now.time())).unwrap_or_default(),
                            self.config.event.time_rounding_minutes,
                        )
                    } else {
                        clock_minute(&self.config.event.default_start_time).unwrap_or(9 * 60)
                    }
                },
                |event| {
                    let time = event.start.to_zoned_datetime(zone.clone());
                    u16::try_from(minute_of_day(time.time())).unwrap_or_default()
                },
            )
    }
}

/// Rounds to the nearest step, but never past the last minute of the day.
fn round_minute(minute: u16, step: u16) -> u16 {
    let step = step.max(1);
    (((minute + step / 2) / step) * step).min(23 * 60 + 59)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{test_support::app_with_mock_events, worker::WorkerUpdate};

    #[tokio::test]
    async fn the_auto_viewport_starts_at_the_configured_day_start() {
        let (mut app, _) = app_with_mock_events().await;
        app.zoom = Zoom::Days(1);
        app.timeline_start_minute = 0;
        app.refresh_auto_timeline_viewport();
        assert_eq!(app.timeline_start_minute, 8 * 60);

        app.config.timeline.day_start = "06:30".into();
        app.zoom = Zoom::Days(7);
        app.refresh_auto_timeline_viewport();
        assert_eq!(app.timeline_start_minute, 6 * 60 + 30);

        app.zoom = Zoom::Fortnight;
        app.timeline_start_minute = 0;
        app.refresh_auto_timeline_viewport();
        assert_eq!(app.timeline_start_minute, 6 * 60 + 30);

        app.zoom = Zoom::Month;
        app.timeline_start_minute = 0;
        app.refresh_auto_timeline_viewport();
        assert_eq!(app.timeline_start_minute, 0);
    }

    #[tokio::test]
    async fn manual_timeline_scroll_survives_refresh_but_date_navigation_reenables_auto() {
        let (mut app, _) = app_with_mock_events().await;
        app.zoom = Zoom::Days(1);
        app.refresh_auto_timeline_viewport();
        app.scroll_timeline(8 * 60);
        let manual = app.timeline_start_minute;
        assert_eq!(app.timeline_viewport_owner, TimelineViewportOwner::Manual);
        app.apply_update(WorkerUpdate::Snapshot(app.snapshot.clone()));
        app.refresh_auto_timeline_viewport();
        assert_eq!(app.timeline_start_minute, manual);

        app.navigate_date(1);
        assert_eq!(app.timeline_viewport_owner, TimelineViewportOwner::Auto);
        app.refresh_auto_timeline_viewport();
        assert_eq!(app.timeline_start_minute, 8 * 60);
    }
}
