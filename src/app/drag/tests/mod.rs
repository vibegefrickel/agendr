use super::*;

use crate::{
    app::{
        App, AppCommand, Clock, Modal, Mode, Zoom,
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

use crate::test_time::berlin;
use crate::test_time::zoned;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::{SignedDuration, ToSpan as _, civil::date};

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
    let (mut app, _) = app_with_mock_events().await;
    let berlin = berlin();
    let start = zoned(&berlin, date(2026, 10, 21).at(9, 30, 0, 0));
    app.clock = Clock::Fixed(start.clone());
    app.zoom = Zoom::Month;
    app.active_date = start.date();
    let event = snapshot_event_mut(&mut app, event_id);
    event.start = start.timestamp();
    event.end = event.start + SignedDuration::from_mins(75);
    let cell = |day: i8, x: u16| crate::hit_test::CalendarMonthCell {
        date: date(2026, 10, day),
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
    let (mut app, _) = timed_month_app("mock-review").await;
    let berlin = berlin();
    let event = snapshot_event_mut(&mut app, "mock-review");
    let first_day = date(2026, 10, 21);
    if all_day {
        event.all_day = true;
        event.all_day_start_date = Some(first_day);
        event.all_day_end_date_exclusive = Some(first_day + 2.days());
    } else {
        let start = zoned(&berlin, date(2026, 10, 21).at(22, 0, 0, 0));
        event.start = start.timestamp();
        event.end = event.start + SignedDuration::from_hours(4);
    }
    let cell = |day: i8, x: u16| crate::hit_test::CalendarMonthCell {
        date: date(2026, 10, day),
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
