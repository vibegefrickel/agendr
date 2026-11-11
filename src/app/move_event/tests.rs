use super::*;
use crate::{
    app::{
        Clock, Mode, Zoom,
        test_support::{
            FIXED_DAY, app_on_fixed_day, app_with_mock_events, key, snapshot_event,
            snapshot_event_mut, status_text,
        },
    },
    backend::CalendarBackend,
    config::Config,
    model::Snapshot,
};
use chrono::{Datelike, Timelike};

#[tokio::test]
async fn trusted_all_day_move_uses_floating_date_identity() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let event: Event = serde_json::from_value(serde_json::json!({
        "id": "trusted-reschedule-event",
        "calendarId": "personal",
        "title": "Holiday",
        "start": "2026-09-09T00:00:00Z",
        "end": "2026-09-10T00:00:00Z",
        "allDay": true,
        "allDayStartDate": "2026-09-10",
        "allDayEndDateExclusive": "2026-09-11",
    }))
    .unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars,
            events: vec![event],
            ..Snapshot::default()
        },
    );
    app.zoom = Zoom::Days(1);
    app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    let Some(AppCommand::Event(EventMutation::Update {
        time_mutation:
            EventTimeMutation::ReplaceAllDay {
                start_date,
                end_date_exclusive,
            },
        ..
    })) = app.move_selected_event(1, 0)
    else {
        panic!("trusted all-day movement must generate an update request");
    };
    assert_eq!(start_date, NaiveDate::from_ymd_opt(2026, 9, 11).unwrap());
    assert_eq!(
        end_date_exclusive,
        NaiveDate::from_ymd_opt(2026, 9, 12).unwrap()
    );
}

#[tokio::test]
async fn moving_by_a_day_keeps_the_local_time_across_a_dst_change() {
    use chrono::TimeZone as _;
    let (mut app, _) = app_with_mock_events().await;
    let berlin = chrono_tz::Europe::Berlin;
    let start = berlin.with_ymd_and_hms(2026, 10, 24, 9, 0, 0).unwrap();
    app.clock = Clock::Fixed(start);
    app.zoom = Zoom::Days(1);
    app.active_date = start.date_naive();
    let id = {
        let event = snapshot_event_mut(&mut app, "mock-review");
        event.start = start.with_timezone(&Utc);
        event.end = event.start + Duration::hours(1);
        event.id.clone()
    };
    app.select_visible_event_id(&id);
    let Some(AppCommand::Event(EventMutation::Update { event: draft, .. })) =
        app.move_selected_event(1, 0)
    else {
        panic!("a timed move must produce an update request");
    };
    let (moved_start, _) = draft.time.as_timed_range().unwrap();
    assert_eq!(moved_start.with_timezone(&berlin).hour(), 9);
    assert_eq!(moved_start.with_timezone(&berlin).day(), 25);
}

#[tokio::test]
async fn a_day_move_across_a_dst_change_keeps_the_start_time_and_the_duration() {
    use chrono::TimeZone as _;
    let (mut app, _) = app_with_mock_events().await;
    let berlin = chrono_tz::Europe::Berlin;
    // 24 Oct 01:00-04:00 is 3 hours. On 25 Oct, the same wall-clock range is 4 hours.
    let start = berlin.with_ymd_and_hms(2026, 10, 24, 1, 0, 0).unwrap();
    app.clock = Clock::Fixed(start);
    app.zoom = Zoom::Days(1);
    app.active_date = start.date_naive();
    let id = {
        let event = snapshot_event_mut(&mut app, "mock-review");
        event.start = start.with_timezone(&Utc);
        event.end = event.start + Duration::hours(3);
        event.id.clone()
    };
    app.select_visible_event_id(&id);
    let Some(AppCommand::Event(EventMutation::Update { event: draft, .. })) =
        app.move_selected_event(1, 0)
    else {
        panic!("a day move across a DST change must produce an update request");
    };
    let (moved_start, moved_end) = draft.time.as_timed_range().unwrap();
    let expected = berlin
        .with_ymd_and_hms(2026, 10, 25, 1, 0, 0)
        .unwrap()
        .with_timezone(&Utc);
    assert_eq!(moved_start, expected);
    assert_eq!(moved_end - moved_start, Duration::hours(3));
    assert!(app.status().is_none());
}

#[tokio::test]
async fn move_action_preserves_timed_duration_and_records_the_typed_update() {
    let (mut app, backend) = app_with_mock_events().await;
    let event = snapshot_event(&app, "mock-review");
    let target = EventMoveTarget::Timed {
        start: event.start + Duration::hours(3),
        end: event.end + Duration::hours(3),
    };
    let Some(AppCommand::Event(EventMutation::Update {
        event: draft,
        span,
        recurrence_scope: scope,
        alarms,
        time_mutation: mutation,
    })) = app.execute_action(UserAction::MoveEvent {
        event_id: event.id.clone(),
        target,
    })
    else {
        panic!("timed movement must produce an update request");
    };
    assert_eq!(
        draft.time.as_timed_range(),
        Some((
            event.start + Duration::hours(3),
            event.end + Duration::hours(3)
        ))
    );
    assert_eq!(span, EventSpan::ThisEvent);
    assert_eq!(scope, None);
    assert_eq!(alarms, AlarmMutation::Preserve);
    assert_eq!(mutation, EventTimeMutation::ReplaceLegacy);

    backend
        .update_event(draft, span, alarms, mutation)
        .await
        .unwrap();
    assert_eq!(
        backend
            .last_updated_time()
            .and_then(|time| time.as_timed_range()),
        Some((
            event.start + Duration::hours(3),
            event.end + Duration::hours(3)
        ))
    );
}

#[tokio::test]
async fn move_action_rejects_legacy_read_only_and_stale_events() {
    let (mut app, _) = app_with_mock_events().await;
    let legacy = Event {
        all_day: true,
        all_day_start_date: None,
        all_day_end_date_exclusive: None,
        ..app.snapshot.events[1].clone()
    };
    app.snapshot.events = vec![legacy.clone()];
    app.execute_action(UserAction::MoveEvent {
        event_id: legacy.id.clone(),
        target: EventMoveTarget::AllDay {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 12).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
        },
    });
    assert_eq!(
        status_text(&app),
        Some("Legacy all-day events must be refreshed before moving")
    );

    let (mut app, _) = app_with_mock_events().await;
    app.snapshot
        .calendars
        .iter_mut()
        .find(|calendar| calendar.id == "work")
        .unwrap()
        .is_writable = false;
    let event = app.snapshot.events[1].clone();
    app.execute_action(UserAction::MoveEvent {
        event_id: event.id,
        target: EventMoveTarget::Timed {
            start: event.start + Duration::hours(1),
            end: event.end + Duration::hours(1),
        },
    });
    assert_eq!(status_text(&app), Some("This calendar is read-only"));

    app.execute_action(UserAction::MoveEvent {
        event_id: "removed-event".into(),
        target: EventMoveTarget::Timed {
            start: Utc::now(),
            end: Utc::now() + Duration::hours(1),
        },
    });
    assert_eq!(status_text(&app), Some("Event no longer exists"));
}

#[tokio::test]
async fn recurring_move_requires_and_uses_an_explicit_scope() {
    let (mut app, _) = app_with_mock_events().await;
    let event = app.snapshot.events[0].clone();
    app.execute_action(UserAction::MoveEvent {
        event_id: event.id.clone(),
        target: EventMoveTarget::Timed {
            start: event.start + Duration::hours(2),
            end: event.end + Duration::hours(2),
        },
    });
    assert_eq!(app.mode(), Mode::RecurringEditScope);
    let Some(AppCommand::Event(EventMutation::Update {
        span,
        recurrence_scope: scope,
        ..
    })) = app.handle_key(key('2'))
    else {
        panic!("future recurring move must produce an update request");
    };
    assert_eq!(span, EventSpan::FutureEvents);
    assert_eq!(scope, Some(RecurrenceMutationScope::FutureEvents));
}

#[tokio::test]
async fn resize_keeps_the_start_and_reports_each_rejected_event() {
    let status = |app: &App| app.status().map(|status| status.text.clone());
    let mut app = app_on_fixed_day().await;
    assert!(app.select_visible_event_id("mock-review"));
    let event = app.selected_event_ref().unwrap().clone();
    let Some(AppCommand::Event(EventMutation::Update {
        event: draft,
        span,
        recurrence_scope,
        alarms,
        time_mutation,
    })) = app.resize_selected_event(30)
    else {
        panic!("a timed resize must produce an update request");
    };
    assert_eq!(
        draft.time.as_timed_range(),
        Some((event.start, event.end + Duration::minutes(30)))
    );
    assert_eq!(draft.occurrence_id.as_deref(), Some("mock-review"));
    assert_eq!(span, EventSpan::ThisEvent);
    assert_eq!(recurrence_scope, None);
    assert_eq!(alarms, AlarmMutation::Preserve);
    assert_eq!(time_mutation, EventTimeMutation::ReplaceLegacy);

    assert!(app.resize_selected_event(-60).is_none());
    assert_eq!(
        status(&app).as_deref(),
        Some("Event duration must remain positive")
    );

    assert!(app.select_visible_event_id("mock-all-day-one"));
    assert!(app.resize_selected_event(15).is_none());
    assert_eq!(
        status(&app).as_deref(),
        Some("Use the event editor for recurring or all-day events")
    );

    app.clear_event_selection();
    assert!(app.resize_selected_event(15).is_none());
    assert_eq!(status(&app).as_deref(), Some("Select an event first"));

    app.snapshot
        .calendars
        .iter_mut()
        .find(|calendar| calendar.id == event.calendar_id)
        .unwrap()
        .is_writable = false;
    assert!(app.select_visible_event_id("mock-review"));
    assert!(app.resize_selected_event(15).is_none());
    assert_eq!(status(&app).as_deref(), Some("This calendar is read-only"));
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn all_day_move_of_an_event_without_a_valid_interval_reports_it() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    // The provider sends `end == start`, but trusted calendar dates.
    let event: Event = serde_json::from_value(serde_json::json!({
        "id": "empty-interval-event",
        "calendarId": "personal",
        "title": "Broken holiday",
        "start": "2026-09-10T00:00:00Z",
        "end": "2026-09-10T00:00:00Z",
        "allDay": true,
        "allDayStartDate": "2026-09-10",
        "allDayEndDateExclusive": "2026-09-11",
    }))
    .unwrap();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars,
            events: vec![event],
            ..Snapshot::default()
        },
    );
    app.zoom = Zoom::Days(1);
    app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    let command = app.execute_action(UserAction::MoveEvent {
        event_id: "empty-interval-event".into(),
        target: EventMoveTarget::AllDay {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 12).unwrap(),
        },
    });
    assert!(command.is_none());
    assert_eq!(
        status_text(&app),
        Some("This event has no valid time interval")
    );
}

#[tokio::test]
async fn moves_in_the_repeated_dst_hour_keep_the_instant_and_the_fold() {
    use chrono::TimeZone as _;
    let berlin = chrono_tz::Europe::Berlin;
    let zone = ClockZone::Named(berlin);
    let utc = |year, month, day, hour| Utc.with_ymd_and_hms(year, month, day, hour, 30, 0).unwrap();
    // 2026-10-25 02:30 exists twice in Berlin: 00:30 UTC (CEST) and 01:30 UTC (CET).
    let (first, second) = (utc(2026, 10, 25, 0), utc(2026, 10, 25, 1));
    assert_eq!(shift_local_days(zone, second, 0), second);
    assert_eq!(shift_local_days(zone, second, 1), utc(2026, 10, 26, 1));
    // 364 days earlier is 2025-10-26, the fall-back night of 2025.
    assert_eq!(shift_local_days(zone, first, -364), utc(2025, 10, 26, 0));
    assert_eq!(shift_local_days(zone, second, -364), utc(2025, 10, 26, 1));

    let (mut app, _) = app_with_mock_events().await;
    app.clock = Clock::Fixed(berlin.from_utc_datetime(&second.naive_utc()));
    app.zoom = Zoom::Days(1);
    app.active_date = NaiveDate::from_ymd_opt(2026, 10, 25).unwrap();
    let id = {
        let event = snapshot_event_mut(&mut app, "mock-review");
        event.start = second;
        event.end = second + Duration::hours(1);
        event.id.clone()
    };
    app.select_visible_event_id(&id);
    let Some(AppCommand::Event(EventMutation::Update { event: draft, .. })) =
        app.resize_selected_event(15)
    else {
        panic!("a timed resize must produce an update request");
    };
    assert_eq!(
        draft.time.as_timed_range(),
        Some((second, second + Duration::minutes(75)))
    );
}

#[tokio::test]
async fn a_day_move_into_a_dst_gap_falls_back_to_twenty_four_hours() {
    use chrono::TimeZone as _;
    let app = app_on_fixed_day().await;
    // 02:30 on 28 March 2026 exists. 02:30 on 29 March 2026 is in the spring-forward gap.
    let instant = chrono_tz::Europe::Berlin
        .with_ymd_and_hms(2026, 3, 28, 2, 30, 0)
        .unwrap()
        .with_timezone(&Utc);
    assert_eq!(
        shift_local_days(app.clock.zone(), instant, 1),
        instant + Duration::days(1)
    );
}

#[tokio::test]
async fn a_keyboard_move_reports_a_missing_selection_and_an_all_day_event_without_a_target() {
    let mut app = app_on_fixed_day().await;
    app.clear_event_selection();
    assert!(app.move_selected_event(1, 0).is_none());
    assert_eq!(status_text(&app), Some("Select an event first"));

    assert!(app.select_visible_event_id("mock-all-day-one"));
    // 100 million days pass the last date that `NaiveDate` holds.
    assert!(app.move_selected_event(100_000_000, 0).is_none());
    assert_eq!(status_text(&app), Some("All-day move is out of range"));

    app.active_date = FIXED_DAY + Duration::days(5);
    assert!(app.select_visible_event_id("mock-all-day-legacy"));
    assert!(app.move_selected_event(1, 0).is_none());
    assert_eq!(
        status_text(&app),
        Some("Legacy all-day events must be refreshed before moving")
    );
}

#[tokio::test]
async fn a_move_target_of_the_wrong_kind_or_another_span_is_rejected() {
    let mut app = app_on_fixed_day().await;
    let all_day = snapshot_event(&app, "mock-all-day-one");
    let (start_date, end_date_exclusive) = all_day.all_day_date_range().unwrap();
    assert!(
        app.execute_action(UserAction::MoveEvent {
            event_id: all_day.id.clone(),
            target: EventMoveTarget::Timed {
                start: all_day.start,
                end: all_day.end,
            },
        })
        .is_none()
    );
    assert_eq!(
        status_text(&app),
        Some("All-day events require a calendar-date move target")
    );

    assert!(
        app.execute_action(UserAction::MoveEvent {
            event_id: all_day.id,
            target: EventMoveTarget::AllDay {
                start_date: start_date + Duration::days(1),
                end_date_exclusive: end_date_exclusive + Duration::days(2),
            },
        })
        .is_none()
    );
    assert_eq!(
        status_text(&app),
        Some("All-day moves must preserve the calendar-date span")
    );

    let timed = snapshot_event(&app, "mock-review");
    assert!(
        app.execute_action(UserAction::MoveEvent {
            event_id: timed.id,
            target: EventMoveTarget::Timed {
                start: timed.start + Duration::hours(1),
                end: timed.end + Duration::hours(2),
            },
        })
        .is_none()
    );
    assert_eq!(
        status_text(&app),
        Some("Timed moves must preserve event duration")
    );
}
