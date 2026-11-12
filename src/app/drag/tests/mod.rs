use super::*;

use crate::{
    app::{
        App, AppCommand, Clock, ClockZone, Modal, Mode, Zoom,
        action::UserAction,
        test_support::{
            FIXED_DAY, app_on_fixed_day, app_with_mock_events, snapshot_event, snapshot_event_mut,
            status_text,
        },
        worker::{EventMutation, WorkerCommand, WorkerUpdate},
    },
    hit_test::CalendarHitGeometry,
    input::{PointerAction, PointerButton, PointerEvent, PointerPosition},
    model::{AlarmMutation, EventSpan, EventTimeMutation},
};

use chrono::{Datelike, Duration, Timelike};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

fn pointer(x: u16, y: u16, action: PointerAction, button: Option<PointerButton>) -> PointerEvent {
    PointerEvent {
        position: Some(PointerPosition { x, y }),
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

fn primary(x: u16, y: u16, action: PointerAction) -> PointerEvent {
    pointer(x, y, action, Some(PointerButton::Primary))
}

/// A Month app on a fixed Berlin clock. `mock-review` runs on Wednesday 21 October 2026 from
/// 09:30 to 10:45. The cells of 21, 23 and 26 October lie side by side, and the event fills a
/// row of 21 October.
async fn timed_month_app(event_id: &str) -> (App, CalendarHitGeometry) {
    use chrono::TimeZone as _;
    let (mut app, _) = app_with_mock_events().await;
    let berlin = chrono_tz::Europe::Berlin;
    let start = berlin.with_ymd_and_hms(2026, 10, 21, 9, 30, 0).unwrap();
    app.clock = Clock::Fixed(start);
    app.zoom = Zoom::Month;
    app.active_date = start.date_naive();
    let event = snapshot_event_mut(&mut app, event_id);
    event.start = start.with_timezone(&Utc);
    event.end = event.start + Duration::minutes(75);
    let cell = |day: u32, x: u16| crate::hit_test::CalendarMonthCell {
        date: NaiveDate::from_ymd_opt(2026, 10, day).unwrap(),
        rect: crate::hit_test::ScreenRect::new(x, 10, 20, 3),
    };
    let geometry = CalendarHitGeometry::Month(crate::hit_test::MonthHitGeometry {
        cells: vec![cell(21, 10), cell(23, 30), cell(26, 50)],
        event_regions: vec![crate::hit_test::CalendarEventRegion {
            event_id: event_id.into(),
            rect: crate::hit_test::ScreenRect::new(10, 11, 20, 1),
        }],
    });
    (app, geometry)
}

/// A Month app whose `mock-review` spans 21 and 22 October 2026. The cells of 21, 22 and 24
/// October lie side by side, and the event fills a row of 21 and of 22 October.
async fn two_day_month_app(all_day: bool) -> (App, CalendarHitGeometry) {
    use chrono::TimeZone as _;
    let (mut app, _) = timed_month_app("mock-review").await;
    let berlin = chrono_tz::Europe::Berlin;
    let event = snapshot_event_mut(&mut app, "mock-review");
    let first_day = NaiveDate::from_ymd_opt(2026, 10, 21).unwrap();
    if all_day {
        event.all_day = true;
        event.all_day_start_date = Some(first_day);
        event.all_day_end_date_exclusive = Some(first_day + Duration::days(2));
    } else {
        let start = berlin.with_ymd_and_hms(2026, 10, 21, 22, 0, 0).unwrap();
        event.start = start.with_timezone(&Utc);
        event.end = event.start + Duration::hours(4);
    }
    let cell = |day: u32, x: u16| crate::hit_test::CalendarMonthCell {
        date: NaiveDate::from_ymd_opt(2026, 10, day).unwrap(),
        rect: crate::hit_test::ScreenRect::new(x, 10, 20, 3),
    };
    let region = |x: u16| crate::hit_test::CalendarEventRegion {
        event_id: "mock-review".into(),
        rect: crate::hit_test::ScreenRect::new(x, 11, 20, 1),
    };
    let geometry = CalendarHitGeometry::Month(crate::hit_test::MonthHitGeometry {
        cells: vec![cell(21, 10), cell(22, 30), cell(24, 50)],
        event_regions: vec![region(10), region(30)],
    });
    (app, geometry)
}

fn existing_event(event_id: &str) -> CalendarHitTarget {
    CalendarHitTarget::ExistingEvent {
        event_id: event_id.into(),
    }
}

mod dispatch;
mod month;
mod pointer;
mod session;
mod wheel;
