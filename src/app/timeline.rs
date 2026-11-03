//! The scroll position of the Day and Week timeline.

use crate::{
    app::{App, View},
    config::clock_minute,
};
use chrono::Timelike;

/// The owner of the Day and Week timeline position. Only a navigation sets the automatic
/// position, so that a redraw never takes the position away from a manual scroll.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimelineViewportOwner {
    #[default]
    Auto,
    Manual,
}

impl App {
    /// Scrolls the timeline by minutes. A manual scroll keeps its position until the date
    /// changes.
    pub fn scroll_timeline(&mut self, delta: i32) {
        let next = (i32::from(self.timeline_start_minute) + delta).clamp(0, 24 * 60 - 60);
        self.timeline_start_minute = next as u16;
        self.timeline_viewport_owner = TimelineViewportOwner::Manual;
    }

    /// Gives the timeline position back to the automatic position after a navigation.
    pub(super) fn reset_timeline_viewport_if_needed(&mut self) {
        if matches!(self.view, View::Day | View::Week) {
            self.timeline_viewport_owner = TimelineViewportOwner::Auto;
        }
    }

    /// Puts the automatic Day/Week viewport at the configured day start, like "Day starts at"
    /// in Calendar.app. A manual scroll keeps its position until the date changes.
    pub fn refresh_auto_timeline_viewport(&mut self) {
        if self.timeline_viewport_owner == TimelineViewportOwner::Auto
            && matches!(self.view, View::Day | View::Week)
        {
            self.timeline_start_minute = self.config.timeline.day_start_minute();
        }
    }

    /// Gives the start minute of a new event: the start of the selected timed event on the
    /// active date, else the rounded current time today, else the configured default start.
    pub fn suggested_start_minute(&self) -> u16 {
        let zone = self.clock.zone();
        self.selected_event_ref()
            .filter(|event| {
                !event.all_day && event.start.with_timezone(&zone).date_naive() == self.active_date
            })
            .map_or_else(
                || {
                    let now = self.clock.zoned_now();
                    if self.active_date == now.date_naive() {
                        round_minute(
                            (now.hour() * 60 + now.minute()) as u16,
                            self.config.event.time_rounding_minutes,
                        )
                    } else {
                        clock_minute(&self.config.event.default_start_time).unwrap_or(9 * 60)
                    }
                },
                |event| {
                    let time = event.start.with_timezone(&zone);
                    (time.hour() * 60 + time.minute()) as u16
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
        app.view = View::Day;
        app.timeline_start_minute = 0;
        app.refresh_auto_timeline_viewport();
        assert_eq!(app.timeline_start_minute, 8 * 60);

        app.config.timeline.day_start = "06:30".into();
        app.view = View::Week;
        app.refresh_auto_timeline_viewport();
        assert_eq!(app.timeline_start_minute, 6 * 60 + 30);

        app.view = View::Month;
        app.timeline_start_minute = 0;
        app.refresh_auto_timeline_viewport();
        assert_eq!(app.timeline_start_minute, 0);
    }

    #[tokio::test]
    async fn manual_timeline_scroll_survives_refresh_but_date_navigation_reenables_auto() {
        let (mut app, _) = app_with_mock_events().await;
        app.view = View::Day;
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
