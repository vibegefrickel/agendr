use super::*;
use crate::range::{RangePriority, RangeReason};

#[tokio::test]
async fn visible_day_uses_trusted_all_day_dates_when_compatibility_instants_miss() {
    let backend = crate::backend::MockBackend::seeded();
    let snapshot = Snapshot {
        calendars: backend.calendars().await.unwrap(),
        events: backend
            .events(
                "2026-09-10T00:00:00Z".parse().unwrap(),
                "2026-09-11T00:00:00Z".parse().unwrap(),
                &[],
            )
            .await
            .unwrap(),
        authorization: AuthorizationStatus::FullAccess,
        updated_at: None,
    };
    let mut app = App::new(Config::default(), snapshot);
    app.zoom = Zoom::Days(1);
    app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    assert!(
        app.visible_events()
            .iter()
            .any(|event| event.id == "mock-all-day-shifted")
    );
}

#[test]
fn visible_fetch_requests_preserve_calendar_date_intent_for_each_view() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();

    app.zoom = Zoom::Days(1);
    assert_eq!(
        app.visible_range_request().all_day_range,
        Some(CalendarDateRange {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
        })
    );

    app.zoom = Zoom::Days(7);
    assert_eq!(
        app.visible_range_request().all_day_range,
        Some(CalendarDateRange {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
        })
    );

    app.zoom = Zoom::Month;
    assert_eq!(
        app.visible_range_request().all_day_range,
        Some(CalendarDateRange {
            start_date: NaiveDate::from_ymd_opt(2026, 8, 31).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 10, 12).unwrap(),
        })
    );
}

#[test]
fn month_visible_range_covers_the_rendered_six_week_grid() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.zoom = Zoom::Month;
    app.active_date = NaiveDate::from_ymd_opt(2026, 9, 15).unwrap();
    let (start, end) = app.view_range();
    assert_eq!(
        start.with_timezone(&ClockZone::Machine).date_naive(),
        NaiveDate::from_ymd_opt(2026, 8, 31).unwrap()
    );
    assert_eq!(
        end.with_timezone(&ClockZone::Machine).date_naive(),
        NaiveDate::from_ymd_opt(2026, 10, 12).unwrap()
    );
}

#[test]
fn ignores_stale_range_completion_state() {
    let mut app = App::new(Config::default(), Snapshot::default());
    let first = app.visible_range_request().id;
    let second = app.visible_range_request().id;
    app.apply_update(WorkerUpdate::RangeLoaded(first));
    assert_eq!(app.visible_range_state, VisibleRangeState::Loading);
    app.apply_update(WorkerUpdate::RangeFailed(second, "failed".into()));
    let VisibleRangeState::Failed(error) = &app.visible_range_state else {
        panic!("expected visible range failure");
    };
    assert_eq!(error.request_id, second);
    assert_eq!(error.error, "failed");
    assert_eq!(error.range.id, second);

    let retry = app.visible_range_request();
    assert!(retry.id > second);
    app.apply_update(WorkerUpdate::RangeLoaded(retry.id));
    assert_eq!(app.visible_range_state, VisibleRangeState::Ready);
}

#[test]
fn retry_shortcut_uses_a_new_request_and_clears_the_old_failure() {
    let mut app = App::new(Config::default(), Snapshot::default());
    let failed = app.visible_range_request();
    app.apply_update(WorkerUpdate::RangeFailed(failed.id, "offline".into()));

    let command = app.handle_key(KeyEvent::new(KeyCode::Char('R'), KeyModifiers::NONE));
    let Some(AppCommand::Worker(WorkerCommand::RefreshRange(retry))) = command else {
        panic!("R should refresh the visible range");
    };
    assert!(retry.id > failed.id);
    assert_eq!(app.visible_range_state, VisibleRangeState::Loading);
    app.apply_update(WorkerUpdate::RangeFailed(failed.id, "stale".into()));
    assert_eq!(app.visible_range_state, VisibleRangeState::Loading);
    app.apply_update(WorkerUpdate::RangeLoaded(retry.id));
    assert_eq!(app.visible_range_state, VisibleRangeState::Ready);
}

#[test]
fn a_range_failure_without_a_stored_request_keeps_a_request_for_the_current_range() {
    let zone = chrono_tz::Europe::Berlin;
    let now = zone.with_ymd_and_hms(2026, 9, 10, 10, 0, 0).unwrap();
    let mut app = App::with_clock(Config::default(), Snapshot::default(), Clock::Fixed(now));
    app.zoom = Zoom::Days(1);
    app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    assert!(app.visible_range.is_none());

    app.apply_update(WorkerUpdate::RangeFailed(0, "Backend is offline".into()));

    let expected = RangeRequest {
        id: 0,
        start: local_midnight_in(&zone, app.active_date),
        end: local_midnight_in(&zone, app.active_date + Duration::days(1)),
        all_day_range: Some(CalendarDateRange {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
        }),
        reason: RangeReason::VisibleWeek,
        priority: RangePriority::Interactive,
    };
    assert_eq!(
        app.visible_range_state,
        VisibleRangeState::Failed(VisibleRangeError {
            request_id: 0,
            range: expected,
            error: "Backend is offline".into(),
            timestamp: now.with_timezone(&Utc),
        })
    );
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Backend is offline")
    );
}
