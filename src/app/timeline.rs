//! The scroll position of the Day and Week timeline.

use crate::app::{App, View};
use chrono::{DateTime, Duration, Local, NaiveTime, Timelike};

/// Who currently owns the Day/Week timeline position.  Automatic positioning
/// is deliberately opt-in at navigation boundaries; a backend redraw must
/// never take the viewport away from someone who has scrolled it manually.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TimelineViewportOwner {
    #[default]
    Auto,
    Manual,
}

impl App {
    pub fn scroll_timeline(&mut self, delta: i32) {
        let next = (i32::from(self.timeline_start_minute) + delta).clamp(0, 24 * 60 - 60);
        self.timeline_start_minute = next as u16;
        self.timeline_viewport_owner = TimelineViewportOwner::Manual;
    }

    pub(super) fn reset_timeline_viewport_if_needed(&mut self) {
        if matches!(self.view, View::Day | View::Week) {
            self.timeline_viewport_owner = TimelineViewportOwner::Auto;
        }
    }

    /// Updates the automatic Day/Week viewport using the real number of
    /// timeline rows supplied by the renderer.  Callers must not use this for
    /// ordinary redraws when the user owns the viewport.
    pub fn refresh_auto_timeline_viewport(&mut self, rows: u16) {
        if self.timeline_viewport_owner == TimelineViewportOwner::Auto
            && matches!(self.view, View::Day | View::Week)
        {
            self.timeline_start_minute =
                self.smart_timeline_start_minute_at(rows, self.clock.now());
        }
    }

    /// Pure focus policy shared by Day and Week.  It bins normal timed events
    /// into the existing 30-minute display rows, ignoring all-day events and
    /// long background-style blocks (six hours or more).  The densest window
    /// wins; ties retain one hour of context before the first useful event.
    pub fn smart_timeline_start_minute_at(&self, rows: u16, now: DateTime<Local>) -> u16 {
        const ROW_MINUTES: u16 = 30;
        const LONG_EVENT_MINUTES: u16 = 6 * 60;
        const ROWS_PER_DAY: usize = (crate::layout::MINUTES_PER_DAY / ROW_MINUTES) as usize;

        if !matches!(self.view, View::Day | View::Week) || rows == 0 {
            return self.timeline_start_minute;
        }
        let visible_rows = rows.min(ROWS_PER_DAY as u16);
        let window_minutes = visible_rows.saturating_mul(ROW_MINUTES);
        let max_start = crate::layout::MINUTES_PER_DAY.saturating_sub(window_minutes);
        let (first_day, end_day) = self.view_date_range();
        let days = (end_day - first_day).num_days().max(0) as usize;
        let mut activity = [0_u16; ROWS_PER_DAY];
        let mut earliest = None;
        let mut nearby_today = None;
        let now_day = now.date_naive();
        let now_minute = (now.hour() * 60 + now.minute()) as u16;

        for event in self.visible_events() {
            if event.all_day {
                continue;
            }
            for offset in 0..days {
                let day = first_day + Duration::days(offset as i64);
                let Some(item) = crate::layout::item_for_day(0, event.start, event.end, false, day)
                else {
                    continue;
                };
                if item.end_minute.saturating_sub(item.start_minute) >= LONG_EVENT_MINUTES {
                    continue;
                }
                earliest = Some(
                    earliest.map_or(item.start_minute, |value: u16| value.min(item.start_minute)),
                );
                let first_row = usize::from(item.start_minute / ROW_MINUTES);
                let last_row = usize::from(item.end_minute.saturating_sub(1) / ROW_MINUTES);
                for row in activity
                    .iter_mut()
                    .take(last_row.min(ROWS_PER_DAY - 1) + 1)
                    .skip(first_row)
                {
                    *row = (*row).saturating_add(1);
                }
                if day == now_day
                    && item.start_minute <= now_minute.saturating_add(120)
                    && item.end_minute.saturating_add(120) >= now_minute
                {
                    nearby_today = Some(
                        nearby_today
                            .map_or(item.start_minute, |value: u16| value.min(item.start_minute)),
                    );
                }
            }
        }

        // Today keeps the clock in view when an appointment is active or
        // imminent.  Historical and future dates never consult the clock.
        if let Some(nearby) = nearby_today {
            let target = nearby.min(now_minute).saturating_sub(window_minutes / 3);
            return ((target / ROW_MINUTES) * ROW_MINUTES).min(max_start);
        }

        let Some(first_useful) = earliest else {
            return if self.active_date == now_day {
                now_minute.saturating_sub(window_minutes / 3).min(max_start)
            } else {
                (9 * 60).min(max_start)
            };
        };
        let preferred = first_useful.saturating_sub(60).min(max_start);
        let window_rows = usize::from(visible_rows);
        let max_row = usize::from(max_start / ROW_MINUTES);
        let mut best = (0_u16, u16::MAX, 0_u16);
        for start_row in 0..=max_row {
            let score = activity[start_row..(start_row + window_rows).min(ROWS_PER_DAY)]
                .iter()
                .copied()
                .sum::<u16>();
            let start = (start_row as u16) * ROW_MINUTES;
            let distance = start.abs_diff(preferred);
            // Maximize activity, then prefer useful context above the first
            // short appointment rather than an arbitrary midnight tie.
            if score > best.0 || (score == best.0 && distance < best.1) {
                best = (score, distance, start);
            }
        }
        best.2
    }

    pub fn suggested_start_minute(&self) -> u16 {
        self.selected_event_ref()
            .filter(|event| {
                !event.all_day && event.start.with_timezone(&Local).date_naive() == self.active_date
            })
            .map_or_else(
                || {
                    let now = self.clock.now();
                    if self.active_date == now.date_naive() {
                        round_minute(
                            (now.hour() * 60 + now.minute()) as u16,
                            self.config.event.time_rounding_minutes,
                        )
                    } else {
                        parse_clock_minute(&self.config.event.default_start_time).unwrap_or(9 * 60)
                    }
                },
                |event| {
                    let time = event.start.with_timezone(&Local);
                    (time.hour() * 60 + time.minute()) as u16
                },
            )
    }
}

fn parse_clock_minute(value: &str) -> Option<u16> {
    let time = NaiveTime::parse_from_str(value, "%H:%M").ok()?;
    Some((time.hour() * 60 + time.minute()) as u16)
}

fn round_minute(minute: u16, step: u16) -> u16 {
    let step = step.max(1);
    (((minute + step / 2) / step) * step).min(23 * 60 + 59)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        test_support::{app_with_mock_events, timeline_event},
        worker::WorkerUpdate,
    };
    use chrono::{NaiveDate, TimeZone};

    #[tokio::test]
    async fn smart_timeline_focus_ignores_long_background_events() {
        let (mut app, _) = app_with_mock_events().await;
        let day = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
        let template = app.snapshot.events[0].clone();
        app.snapshot.events = vec![
            timeline_event(&template, day, 0, 24 * 60, "background"),
            timeline_event(&template, day, 8 * 60, 17 * 60, "workday"),
            timeline_event(&template, day, 9 * 60, 9 * 60 + 30, "QNAP"),
            timeline_event(&template, day, 9 * 60 + 45, 10 * 60, "Stand-up"),
            timeline_event(&template, day, 12 * 60 + 30, 13 * 60 + 30, "Music"),
            timeline_event(&template, day, 15 * 60 + 45, 16 * 60, "Review"),
        ];
        app.active_date = day;
        app.view = View::Day;
        let now = Local
            .with_ymd_and_hms(2026, 8, 1, 12, 0, 0)
            .single()
            .unwrap();

        let start = app.smart_timeline_start_minute_at(16, now);
        assert!((7 * 60..=9 * 60).contains(&start), "start={start}");
    }

    #[tokio::test]
    async fn smart_timeline_focus_keeps_legitimate_early_appointments() {
        let (mut app, _) = app_with_mock_events().await;
        let day = NaiveDate::from_ymd_opt(2026, 8, 28).unwrap();
        let template = app.snapshot.events[0].clone();
        app.snapshot.events = vec![
            timeline_event(&template, day, 30, 60, "Early one"),
            timeline_event(&template, day, 90, 120, "Early two"),
            timeline_event(&template, day, 180, 210, "Early three"),
        ];
        app.active_date = day;
        app.view = View::Day;
        let now = Local
            .with_ymd_and_hms(2026, 8, 1, 12, 0, 0)
            .single()
            .unwrap();
        assert!(app.smart_timeline_start_minute_at(8, now) <= 30);
    }

    #[tokio::test]
    async fn smart_timeline_today_can_bias_toward_an_imminent_appointment() {
        let (mut app, _) = app_with_mock_events().await;
        let day = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
        let template = app.snapshot.events[0].clone();
        app.snapshot.events = vec![timeline_event(
            &template,
            day,
            12 * 60 + 30,
            13 * 60,
            "Next",
        )];
        app.active_date = day;
        app.view = View::Day;
        let now = Local
            .with_ymd_and_hms(2026, 8, 27, 12, 0, 0)
            .single()
            .unwrap();
        let start = app.smart_timeline_start_minute_at(8, now);
        assert!((10 * 60..=12 * 60).contains(&start), "start={start}");
    }

    #[tokio::test]
    async fn manual_timeline_scroll_survives_refresh_but_date_navigation_reenables_auto() {
        let (mut app, _) = app_with_mock_events().await;
        app.view = View::Day;
        app.refresh_auto_timeline_viewport(12);
        app.scroll_timeline(8 * 60);
        let manual = app.timeline_start_minute;
        assert_eq!(app.timeline_viewport_owner, TimelineViewportOwner::Manual);
        app.apply_update(WorkerUpdate::Snapshot(app.snapshot.clone()));
        app.refresh_auto_timeline_viewport(12);
        assert_eq!(app.timeline_start_minute, manual);

        app.navigate_date(1);
        assert_eq!(app.timeline_viewport_owner, TimelineViewportOwner::Auto);
    }

    #[tokio::test]
    async fn week_uses_the_same_smart_timeline_focus_policy() {
        let (mut app, _) = app_with_mock_events().await;
        let day = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
        let template = app.snapshot.events[0].clone();
        app.snapshot.events = vec![
            timeline_event(&template, day + Duration::days(2), 0, 24 * 60, "background"),
            timeline_event(
                &template,
                day + Duration::days(2),
                9 * 60,
                9 * 60 + 30,
                "Planning",
            ),
            timeline_event(
                &template,
                day + Duration::days(4),
                15 * 60,
                16 * 60,
                "Review",
            ),
        ];
        app.active_date = day;
        app.view = View::Week;
        let now = Local
            .with_ymd_and_hms(2026, 8, 1, 12, 0, 0)
            .single()
            .unwrap();
        assert_ne!(app.smart_timeline_start_minute_at(12, now), 0);
    }
}
