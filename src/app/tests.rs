use super::*;
use crate::{
    app::test_support::{app_with_mock_events, dispatch_session, key, open_search, timeline_event},
    backend::CalendarBackend,
    hit_test::CalendarHitGeometry,
    input::{PointerAction, PointerEvent},
    model::{AuthorizationStatus, EventDraft, EventSpan, RecurrenceMutationScope},
};
use chrono::TimeZone;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

#[test]
fn a_fixed_clock_sets_the_start_date_and_the_today_key() {
    let date = NaiveDate::from_ymd_opt(2026, 1, 14).unwrap();
    let instant = chrono_tz::Europe::Berlin
        .from_local_datetime(&date.and_hms_opt(10, 30, 0).unwrap())
        .single()
        .unwrap();
    let mut app = App::with_clock(
        Config::default(),
        Snapshot::default(),
        Clock::Fixed(instant),
    );
    assert_eq!(app.active_date, date);
    assert_eq!(app.clock.zoned_now(), instant);
    app.active_date = date + Duration::days(40);
    app.handle_key(KeyEvent::new(KeyCode::Char('t'), KeyModifiers::NONE));
    assert_eq!(app.active_date, date);
    assert_eq!(Clock::default(), Clock::System);
}

#[tokio::test]
async fn a_fixed_clock_in_a_named_zone_controls_today_the_event_days_and_a_new_form() {
    // 12:00 UTC is 02:00 on 1 November in Kiritimati (UTC+14) and 01:00 on 31 October in
    // Pago Pago (UTC-11). At most one of the two zones is the zone of the machine.
    let instant = Utc.with_ymd_and_hms(2026, 10, 31, 12, 0, 0).unwrap();
    let date = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
    // 09:30 to 11:30 UTC crosses midnight in both zones, on other dates in each zone.
    let event: Event = serde_json::from_value(serde_json::json!({
        "id": "late-call",
        "calendarId": "work",
        "title": "Late call",
        "start": "2026-10-31T09:30:00Z",
        "end": "2026-10-31T11:30:00Z",
        "allDay": false,
    }))
    .unwrap();
    let mut calendars = crate::backend::MockBackend::seeded()
        .calendars()
        .await
        .unwrap();
    for calendar in &mut calendars {
        calendar.enabled = true;
    }
    let cases = [
        (
            chrono_tz::Pacific::Kiritimati,
            date(11, 1),
            [date(10, 31), date(11, 1)],
        ),
        (
            chrono_tz::Pacific::Pago_Pago,
            date(10, 31),
            [date(10, 30), date(10, 31)],
        ),
    ];
    for (zone, today, event_days) in cases {
        let snapshot = Snapshot {
            calendars: calendars.clone(),
            events: vec![event.clone()],
            ..Snapshot::default()
        };
        let mut app = App::with_clock(
            Config::default(),
            snapshot,
            Clock::Fixed(instant.with_timezone(&zone)),
        );
        assert_eq!(app.clock.today(), today, "{zone}");
        assert_eq!(app.active_date, today, "{zone}");
        let zone_of_app = app.clock.zone();
        let shown_on = |day| event.occurs_on_in(&zone_of_app, day);
        assert!(!shown_on(event_days[0] - Duration::days(1)), "{zone}");
        assert!(shown_on(event_days[0]) && shown_on(event_days[1]), "{zone}");
        assert!(!shown_on(event_days[1] + Duration::days(1)), "{zone}");
        assert_eq!(app.month_cell_events(event_days[1]).len(), 1, "{zone}");

        // The form takes its start from `suggested_start_minute` and its zone name from the
        // draft of `EventDraft::new_in`. The model test
        // `draft_today_starts_at_the_next_hour_after_the_given_instant` covers the `now` argument.
        app.begin_new_form();
        let clock = app.clock;
        let form = app.event_form_mut().unwrap();
        form.title = "Draft".into();
        assert_eq!(form.time_zone, zone.name(), "{zone}");
        let (draft, _, _) = form.to_draft(&calendars, clock).unwrap();
        let (start, _) = draft.time.as_timed_range().unwrap();
        assert_eq!(
            start, instant,
            "{zone}: a new form starts at the current hour"
        );
    }
}

#[tokio::test]
async fn agenda_today_key_clears_future_focus_and_releases_anchor_on_navigation() {
    let (mut app, _) = app_with_mock_events().await;
    let today = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
    let mut future = app.snapshot.events[0].clone();
    future.all_day = false;
    future.start = local_midnight_in(&ClockZone::Machine, today + Duration::days(20));
    future.end = future.start + Duration::hours(1);
    app.snapshot.events = vec![future];
    app.view = View::Agenda;
    for initial in [today - Duration::days(30), today + Duration::days(19)] {
        app.active_date = initial;
        app.selected_event = 0;
        assert!(matches!(
            app.handle_key_at(key('t'), today),
            Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
        ));
        assert_eq!(app.active_date, today);
        assert_eq!(app.view_date_range().0, today);
        assert!(app.selected_event_ref().is_none());
        assert_eq!(app.agenda_anchor, AgendaAnchor::Today);
    }
    app.handle_key_at(key('j'), today);
    assert_eq!(app.agenda_anchor, AgendaAnchor::Selection);
    assert!(app.selected_event_ref().is_some());
}

#[tokio::test]
async fn t_is_the_only_today_shortcut_and_preserves_only_representable_identity() {
    let (mut app, _) = app_with_mock_events().await;
    let today = NaiveDate::from_ymd_opt(2026, 9, 28).unwrap();
    let historical = today - Duration::days(40);
    let mut past = app.snapshot.events[0].clone();
    past.id = "past".into();
    past.all_day = false;
    past.start = local_midnight_in(&ClockZone::Machine, historical);
    past.end = local_midnight_in(&ClockZone::Machine, historical + Duration::days(1));
    let mut ongoing = past.clone();
    ongoing.id = "ongoing".into();
    ongoing.end = local_midnight_in(&ClockZone::Machine, today + Duration::days(2));
    app.snapshot.events = vec![past, ongoing];
    for view in [View::Day, View::Week, View::Month, View::Agenda] {
        app.view = view;
        app.active_date = historical;
        app.clear_event_selection();
        assert!(matches!(
            app.handle_key_at(key('t'), today),
            Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
        ));
        assert_eq!(app.active_date, today);
    }

    for view in [View::Day, View::Week, View::Month, View::Agenda] {
        for id in ["ongoing", "past"] {
            app.view = view;
            app.active_date = historical;
            assert!(app.select_visible_event_id(id));
            assert!(matches!(
                app.handle_key_at(key('t'), today),
                Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
            ));
            assert_eq!(app.active_date, today);
            assert_eq!(
                app.selected_event_ref().map(|event| event.id.as_str()),
                (id == "ongoing").then_some("ongoing"),
                "{view:?} must restore only the same representable event"
            );
        }
    }

    for view in [View::Day, View::Week, View::Month, View::Agenda] {
        app.view = view;
        app.active_date = historical;
        assert!(app.handle_key_at(key('.'), today).is_none());
        assert_eq!(app.active_date, historical);
    }

    open_search(&mut app, "");
    assert!(app.handle_key_at(key('t'), today).is_none());
    assert_eq!(app.query_list().unwrap().query, "t");
    assert_eq!(app.active_date, historical);

    app.reset_modals_to(Modal::QuickAdd(String::new()));
    assert!(app.handle_key_at(key('t'), today).is_none());
    assert_eq!(app.input_line(), Some("t"));
    assert_eq!(app.active_date, historical);
}

fn recurring_occurrences(source: &Event) -> Vec<Event> {
    (1..=5)
        .map(|index| {
            let mut event = source.clone();
            event.id = format!("A{index}");
            event.start = source.start + Duration::days(i64::from(index - 1));
            event.end = event.start + Duration::minutes(30);
            event
        })
        .collect()
}

#[tokio::test]
async fn mutation_response_identity_is_preferred_after_a_split_snapshot() {
    let (mut app, _) = app_with_mock_events().await;
    let occurrences = recurring_occurrences(&app.snapshot.events[0]);
    app.snapshot.events = occurrences.clone();
    app.view = View::Agenda;
    app.selected_event = 2;
    let mut replacement = occurrences[2].clone();
    replacement.id = "B3".into();
    let mut refreshed = vec![occurrences[0].clone(), occurrences[1].clone(), replacement];
    for (index, occurrence) in occurrences.iter().enumerate().skip(3) {
        let mut event = occurrence.clone();
        event.id = format!("B{}", index + 1);
        refreshed.push(event);
    }

    let draft = EventDraft::new(occurrences[2].calendar_id.clone(), app.active_date);
    let session = dispatch_session(
        &mut app,
        EventMutation::Update {
            event: draft,
            span: EventSpan::FutureEvents,
            recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
            alarms: crate::model::AlarmMutation::Preserve,
            time_mutation: crate::model::EventTimeMutation::Preserve,
        },
    );
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: "B3".into(),
            before_interval: (occurrences[2].start, occurrences[2].end),
            after_interval: (occurrences[2].start, occurrences[2].end),
            recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
        },
    });
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: refreshed,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert_eq!(app.selected_event_ref().unwrap().id, "B3");
}

#[tokio::test]
async fn removed_recurring_selection_clears_focus_and_closes_details() {
    let (mut app, _) = app_with_mock_events().await;
    let occurrences = recurring_occurrences(&app.snapshot.events[0]);
    app.snapshot.events = occurrences.clone();
    app.view = View::Agenda;
    app.selected_event = 2;
    app.enter_modal(Modal::Details { scroll: 0 });
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: occurrences[..2].to_vec(),
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert_eq!(app.mode(), Mode::Normal);
    assert!(app.selected_event_ref().is_none());
}

#[tokio::test]
async fn empty_snapshot_clears_a_deleted_recurring_selection_safely() {
    let (mut app, _) = app_with_mock_events().await;
    app.snapshot.events = recurring_occurrences(&app.snapshot.events[0]);
    app.view = View::Agenda;
    app.selected_event = 2;
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert!(app.selected_event_ref().is_none());
    assert_eq!(app.selected_event, usize::MAX);
}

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
    app.view = View::Day;
    app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    assert!(
        app.visible_events()
            .iter()
            .any(|event| event.id == "mock-all-day-shifted")
    );
}

#[test]
fn daily_navigation_updates_the_week_window_and_snapshot_refresh_keeps_the_date() {
    let mut app = App::new(Config::default(), Snapshot::default());
    let start = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    app.view = View::Week;
    app.active_date = start;

    let Some(AppCommand::Worker(WorkerCommand::EnsureRange(request))) = app.handle_key(key('l'))
    else {
        panic!("daily navigation must request the newly visible range");
    };
    assert_eq!(app.active_date, start + Duration::days(1));
    assert_eq!(
        request.all_day_range,
        Some(CalendarDateRange {
            start_date: start + Duration::days(1),
            end_date_exclusive: start + Duration::days(8),
        })
    );

    // Range loading is authoritative for cached data only. It must not
    // restore a date from the pre-navigation snapshot.
    app.apply_update(WorkerUpdate::RangeStarted(request.id));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot::default()));
    app.apply_update(WorkerUpdate::RangeLoaded(request.id));
    assert_eq!(app.active_date, start + Duration::days(1));
    assert_eq!(app.visible_range_state, VisibleRangeState::Ready);

    let Some(AppCommand::Worker(WorkerCommand::EnsureRange(previous))) = app.handle_key(key('h'))
    else {
        panic!("reverse daily navigation must request the newly visible range");
    };
    assert_eq!(app.active_date, start);
    assert_eq!(
        previous.all_day_range,
        Some(CalendarDateRange {
            start_date: start,
            end_date_exclusive: start + Duration::days(7),
        })
    );

    let Some(AppCommand::Worker(WorkerCommand::EnsureRange(next))) =
        app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE))
    else {
        panic!("right arrow must use daily navigation");
    };
    assert_eq!(app.active_date, start + Duration::days(1));
    assert_eq!(next.all_day_range, request.all_day_range);

    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE)),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, start);

    app.view = View::Month;
    app.active_date = NaiveDate::from_ymd_opt(2026, 9, 30).unwrap();
    let september = app.visible_range_request().all_day_range;
    let Some(AppCommand::Worker(WorkerCommand::EnsureRange(october))) = app.handle_key(key('l'))
    else {
        panic!("month-boundary navigation must request the new month window");
    };
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(2026, 10, 1).unwrap()
    );
    assert_ne!(october.all_day_range, september);
}

#[test]
fn month_navigation_uses_days_horizontally_and_weeks_vertically() {
    let mut app = App::new(Config::default(), Snapshot::default());
    let start = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    app.view = View::Month;
    app.active_date = start;
    app.selected_event = 3;

    assert!(matches!(
        app.handle_key(key('h')),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, start - Duration::days(1));
    assert!(app.selected_event_ref().is_none());
    assert!(matches!(
        app.handle_key(key('l')),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, start);

    assert!(matches!(
        app.handle_key(key('j')),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, start + Duration::days(7));
    assert!(matches!(
        app.handle_key(key('k')),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, start);

    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, start + Duration::days(7));
    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE)),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, start);
}

#[tokio::test]
async fn day_navigation_keeps_j_and_k_as_event_selection() {
    let (mut app, _) = app_with_mock_events().await;
    let mut second = app.snapshot.events[0].clone();
    second.id = "day-selection-second".into();
    second.start += Duration::minutes(1);
    second.end += Duration::minutes(1);
    app.active_date = second.start.with_timezone(&ClockZone::Machine).date_naive();
    app.view = View::Day;
    app.snapshot.events.push(second);
    app.selected_event = 0;
    let date = app.active_date;

    assert!(app.visible_events().len() >= 2);
    assert!(app.handle_key(key('j')).is_none());
    assert_eq!(app.selected_event, 1);
    assert_eq!(app.active_date, date);
    assert!(app.handle_key(key('k')).is_none());
    assert_eq!(app.selected_event, 0);
    assert_eq!(app.active_date, date);
}

#[tokio::test]
async fn month_tab_cycles_events_on_the_active_date_for_details_and_actions() {
    let (mut app, _) = app_with_mock_events().await;
    let mut first = app.snapshot.events[0].clone();
    first.id = "month-event-first".into();
    first.has_recurrence = false;
    first.recurrence.clear();
    let mut second = first.clone();
    second.id = "month-event-second".into();
    second.start += Duration::hours(1);
    second.end += Duration::hours(1);
    app.snapshot.events = vec![first.clone(), second.clone()];
    app.view = View::Month;
    app.active_date = first.start.with_timezone(&ClockZone::Machine).date_naive();
    app.selected_event = usize::MAX;

    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some(first.id.as_str())
    );
    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some(second.id.as_str())
    );
    assert!(
        app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT))
            .is_none()
    );
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some(first.id.as_str())
    );

    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Details);
}

#[test]
fn visible_fetch_requests_preserve_calendar_date_intent_for_each_view() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();

    app.view = View::Day;
    assert_eq!(
        app.visible_range_request().all_day_range,
        Some(CalendarDateRange {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
        })
    );

    app.view = View::Week;
    assert_eq!(
        app.visible_range_request().all_day_range,
        Some(CalendarDateRange {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 17).unwrap(),
        })
    );

    app.view = View::Month;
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
    app.view = View::Month;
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
fn backend_updates_do_not_reset_interaction_state() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.view = View::Month;
    app.active_date = NaiveDate::from_ymd_opt(2030, 10, 1).unwrap();
    app.selected_event = 3;
    app.timeline_start_minute = 600;
    app.sidebar_visible = true;
    open_search(&mut app, "planning");

    app.apply_update(WorkerUpdate::BackendState(BackendState::Restarting));

    assert_eq!(app.backend.state, BackendState::Restarting);
    assert_eq!(app.view, View::Month);
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(2030, 10, 1).unwrap()
    );
    assert_eq!(app.selected_event, 3);
    assert_eq!(app.timeline_start_minute, 600);
    assert!(app.sidebar_visible);
    assert_eq!(app.query_list().unwrap().query, "planning");
}

#[tokio::test]
async fn snapshot_refresh_preserves_the_selected_event_id() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let events = backend
        .events(
            Utc::now() - Duration::days(7),
            Utc::now() + Duration::days(7),
            &[],
        )
        .await
        .unwrap();
    let snapshot = Snapshot {
        calendars,
        events: events.clone(),
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    };
    let mut app = App::new(Config::default(), snapshot);
    app.selected_event = 1;
    let selected_id = app.selected_event_ref().unwrap().id.clone();

    let mut refreshed = events;
    refreshed.reverse();
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: refreshed,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));

    assert_eq!(app.selected_event_ref().unwrap().id, selected_id);
}

#[tokio::test]
async fn cross_view_switches_preserve_the_concrete_occurrence_and_date() {
    let (mut app, _) = app_with_mock_events().await;
    let day = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    let template = app.snapshot.events[0].clone();
    let mut selected = timeline_event(&template, day, 9 * 60, 10 * 60, "selected");
    selected.id = "occurrence-selected".into();
    selected.provider_id = Some("shared-provider-shape".into());
    selected.series_id = Some("shared-series".into());
    let mut other = timeline_event(&template, day + Duration::days(2), 9 * 60, 10 * 60, "other");
    other.id = "occurrence-other".into();
    other.provider_id = Some("shared-provider-shape".into());
    other.series_id = Some("shared-series".into());
    app.snapshot.events = vec![selected, other];
    app.active_date = day;
    app.view = View::Day;
    app.selected_event = 0;

    for view in [View::Week, View::Day, View::Agenda, View::Month, View::Day] {
        assert!(matches!(
            app.execute_action(UserAction::ChangeView(view)),
            Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
        ));
        assert_eq!(
            app.active_date, day,
            "{view:?} must retain the occurrence date"
        );
        assert_eq!(
            app.selected_event_ref().map(|event| event.id.as_str()),
            Some("occurrence-selected"),
            "{view:?} must retain the concrete occurrence rather than its provider/series ID"
        );
    }

    app.timeline_start_minute = 11 * 60;
    app.timeline_viewport_owner = TimelineViewportOwner::Manual;
    let _ = app.execute_action(UserAction::ChangeView(View::Agenda));
    let _ = app.execute_action(UserAction::ChangeView(View::Week));
    assert_eq!(app.timeline_start_minute, 11 * 60);
    assert_eq!(app.timeline_viewport_owner, TimelineViewportOwner::Manual);
}

#[tokio::test]
async fn startup_and_refresh_keep_active_date_as_the_view_anchor() {
    let (seed, _) = app_with_mock_events().await;
    let today = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
    let mut long_running = seed.snapshot.events[0].clone();
    long_running.id = "long-running-occurrence".into();
    long_running.title = "July through September".into();
    long_running.all_day = false;
    long_running.all_day_start_date = None;
    long_running.all_day_end_date_exclusive = None;
    long_running.start = local_midnight_in(
        &ClockZone::Machine,
        NaiveDate::from_ymd_opt(2026, 7, 20).unwrap(),
    );
    long_running.end = local_midnight_in(
        &ClockZone::Machine,
        NaiveDate::from_ymd_opt(2026, 9, 2).unwrap(),
    );
    let mut other = long_running.clone();
    other.id = "august-neighbour".into();
    other.start = local_midnight_in(&ClockZone::Machine, today) + Duration::hours(9);
    other.end = other.start + Duration::hours(1);

    let snapshot = Snapshot {
        calendars: seed.snapshot.calendars,
        events: vec![long_running.clone(), other.clone()],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    };
    let mut app = App::new_for_test(Config::default(), snapshot, today);
    assert_eq!(
        app.active_date, today,
        "fresh startup uses the injected local date"
    );
    assert!(app.select_visible_event_id(&long_running.id));

    for view in [View::Week, View::Month, View::Agenda, View::Day] {
        let _ = app.execute_action(UserAction::ChangeView(view));
        assert_eq!(app.active_date, today, "{view:?} must keep its date anchor");
        assert_eq!(
            app.selected_event_ref().map(|event| event.id.as_str()),
            Some(long_running.id.as_str()),
            "{view:?} may retain focus, but focus must not replace the date anchor"
        );
    }

    app.view = View::Month;
    assert_eq!(app.active_date.month(), 8, "Month is August, not July");
    app.view = View::Agenda;
    assert_eq!(
        app.view_date_range().0,
        today,
        "Agenda begins at active_date rather than the event source start"
    );

    let mut reordered = app.snapshot.clone();
    reordered.events.reverse();
    app.apply_update(WorkerUpdate::Snapshot(reordered));
    assert_eq!(app.active_date, today);
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some(long_running.id.as_str())
    );

    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: vec![other],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert_eq!(
        app.active_date, today,
        "removing focus cannot move the date"
    );
    assert!(app.selected_event_ref().is_none());

    let _ = app.go_to_today_at(today);
    for view in [View::Day, View::Week, View::Month, View::Agenda] {
        app.set_view(view);
        assert_eq!(
            app.active_date, today,
            "Today anchors {view:?} deterministically"
        );
    }
}

#[tokio::test]
async fn month_hidden_selection_and_pointer_hit_restore_the_same_event_in_day() {
    let (mut app, _) = app_with_mock_events().await;
    let day = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    let template = app.snapshot.events[0].clone();
    app.snapshot.events = (0..10)
        .map(|index| {
            let mut event = timeline_event(&template, day, 9 * 60, 10 * 60, "dense");
            event.id = format!("month-occurrence-{index}");
            event.title = format!("Dense {index}");
            event
        })
        .collect();
    app.active_date = day;
    app.view = View::Month;
    app.selected_event = 9;
    let hidden_id = app.selected_event_ref().unwrap().id.clone();
    let Some(CalendarHitGeometry::Month(month_geometry)) =
        crate::ui::calendar_hit_geometry(&app, ratatui::layout::Rect::new(0, 0, 120, 40))
    else {
        panic!("month geometry must be available");
    };
    assert!(
        !month_geometry
            .event_regions
            .iter()
            .any(|region| region.event_id == hidden_id),
        "the selected occurrence is deliberately behind the overflow row"
    );
    let _ = app.execute_action(UserAction::ChangeView(View::Day));
    assert_eq!(app.active_date, day);
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some(hidden_id.as_str())
    );

    let Some(CalendarHitGeometry::Day(day_geometry)) =
        crate::ui::calendar_hit_geometry(&app, ratatui::layout::Rect::new(0, 0, 160, 60))
    else {
        panic!("day geometry must be available");
    };
    let hit = day_geometry
        .event_regions
        .iter()
        .find(|region| region.event_id == "month-occurrence-0")
        .unwrap();
    let _ = app.handle_pointer_with_hit_test(
        PointerEvent {
            position: Some(crate::input::PointerPosition {
                x: hit.rect.x,
                y: hit.rect.y,
            }),
            button: Some(crate::input::PointerButton::Primary),
            action: PointerAction::Press,
        },
        Some(&CalendarHitGeometry::Day(day_geometry)),
    );
    let _ = app.execute_action(UserAction::ChangeView(View::Week));
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some("month-occurrence-0")
    );
}

#[tokio::test]
async fn refresh_removal_clears_selection_instead_of_reusing_its_index() {
    let (mut app, _) = app_with_mock_events().await;
    app.view = View::Day;
    let date = app.snapshot.events[0].display_start_date_in(&app.clock.zone());
    app.active_date = date;
    let mut selected = app.snapshot.events[0].clone();
    selected.id = "selected-to-remove".into();
    let mut neighbour = selected.clone();
    neighbour.id = "unrelated-neighbour".into();
    neighbour.start += Duration::minutes(15);
    neighbour.end += Duration::minutes(15);
    app.snapshot.events = vec![selected, neighbour.clone()];
    app.selected_event = 0;
    app.apply_update(WorkerUpdate::BackendState(BackendState::Restarting));
    app.apply_update(WorkerUpdate::BackendState(BackendState::Connected));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: vec![neighbour],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert!(app.selected_event_ref().is_none());
    assert_ne!(app.selected_event, 0);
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
