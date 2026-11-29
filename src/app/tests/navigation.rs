use super::*;
use crate::test_time::{berlin, zoned};
use jiff::{SignedDuration, ToSpan as _, civil::date};

#[test]
fn daily_navigation_updates_the_week_window_and_snapshot_refresh_keeps_the_date() {
    let mut app = App::new(Config::default(), Snapshot::default());
    let start = date(2026, 9, 10);
    app.zoom = Zoom::Days(7);
    app.active_date = start;

    let Some(AppCommand::Worker(WorkerCommand::EnsureRange(request))) = app.handle_key(key('l'))
    else {
        panic!("daily navigation must request the newly visible range");
    };
    assert_eq!(app.active_date, start + SignedDuration::from_hours(24));
    assert_eq!(
        request.all_day_range,
        Some(CalendarDateRange {
            start_date: start + SignedDuration::from_hours(24),
            end_date_exclusive: start + SignedDuration::from_hours(8 * 24),
        })
    );

    // A range load replaces the cached events only. It does not restore the date from before
    // the navigation.
    app.apply_update(WorkerUpdate::RangeStarted(request.id));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot::default()));
    app.apply_update(WorkerUpdate::RangeLoaded(request.id));
    assert_eq!(app.active_date, start + SignedDuration::from_hours(24));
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
            end_date_exclusive: start + SignedDuration::from_hours(7 * 24),
        })
    );

    let Some(AppCommand::Worker(WorkerCommand::EnsureRange(next))) =
        app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE))
    else {
        panic!("right arrow must use daily navigation");
    };
    assert_eq!(app.active_date, start + SignedDuration::from_hours(24));
    assert_eq!(next.all_day_range, request.all_day_range);

    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Left, KeyModifiers::NONE)),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, start);

    app.zoom = Zoom::Month;
    app.active_date = date(2026, 9, 30);
    let september = app.visible_range_request().all_day_range;
    let Some(AppCommand::Worker(WorkerCommand::EnsureRange(october))) = app.handle_key(key('l'))
    else {
        panic!("month-boundary navigation must request the new month window");
    };
    assert_eq!(app.active_date, date(2026, 10, 1));
    assert_ne!(october.all_day_range, september);
}

#[test]
fn month_navigation_uses_days_horizontally_and_weeks_vertically() {
    let mut app = App::new(Config::default(), Snapshot::default());
    let start = date(2026, 9, 10);
    app.zoom = Zoom::Month;
    app.active_date = start;
    app.selected_event = 3;

    assert!(matches!(
        app.handle_key(key('h')),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, start - SignedDuration::from_hours(24));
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
    assert_eq!(app.active_date, start + SignedDuration::from_hours(7 * 24));
    assert!(matches!(
        app.handle_key(key('k')),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, start);

    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Down, KeyModifiers::NONE)),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, start + SignedDuration::from_hours(7 * 24));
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
    second.start += SignedDuration::from_mins(1);
    second.end += SignedDuration::from_mins(1);
    app.active_date = second.start.to_zoned_datetime(app.clock.zone()).date();
    app.zoom = Zoom::Days(1);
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
async fn month_tab_cycles_events_on_the_active_date_for_the_editor_and_actions() {
    let (mut app, _) = app_with_mock_events().await;
    let mut first = app.snapshot.events[0].clone();
    first.id = "month-event-first".into();
    first.has_recurrence = false;
    first.recurrence.clear();
    let mut second = first.clone();
    second.id = "month-event-second".into();
    second.start += SignedDuration::from_hours(1);
    second.end += SignedDuration::from_hours(1);
    app.snapshot.events = vec![first.clone(), second.clone()];
    app.zoom = Zoom::Month;
    app.active_date = first.start.to_zoned_datetime(app.clock.zone()).date();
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

    // Enter in the Month opens the seven days of the selected day, with the event still
    // selected.
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(app.zoom, Zoom::Days(7));
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some(first.id.as_str())
    );
}

#[tokio::test]
async fn cross_view_switches_preserve_the_concrete_occurrence_and_date() {
    let (mut app, _) = app_with_mock_events().await;
    let day = date(2026, 9, 10);
    let template = app.snapshot.events[0].clone();
    let mut selected = timeline_event(&template, day, 9 * 60, 10 * 60, "selected");
    selected.id = "occurrence-selected".into();
    selected.provider_id = Some("shared-provider-shape".into());
    selected.series_id = Some("shared-series".into());
    let mut other = timeline_event(&template, day + 2.days(), 9 * 60, 10 * 60, "other");
    other.id = "occurrence-other".into();
    other.provider_id = Some("shared-provider-shape".into());
    other.series_id = Some("shared-series".into());
    app.snapshot.events = vec![selected, other];
    app.active_date = day;
    app.zoom = Zoom::Days(1);
    app.selected_event = 0;

    for view in [
        Zoom::Days(7),
        Zoom::Days(1),
        Zoom::Agenda,
        Zoom::Month,
        Zoom::Days(1),
    ] {
        assert!(matches!(
            app.zoom_to(view),
            AppCommand::Worker(WorkerCommand::EnsureRange(_))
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
    let _ = app.zoom_to(Zoom::Agenda);
    let _ = app.zoom_to(Zoom::Days(7));
    assert_eq!(app.timeline_start_minute, 11 * 60);
    assert_eq!(app.timeline_viewport_owner, TimelineViewportOwner::Manual);
}

#[tokio::test]
async fn startup_and_refresh_keep_active_date_as_the_view_anchor() {
    let (seed, _) = app_with_mock_events().await;
    let today = date(2026, 8, 27);
    let mut long_running = seed.snapshot.events[0].clone();
    long_running.id = "long-running-occurrence".into();
    long_running.title = "July through September".into();
    long_running.all_day = false;
    long_running.all_day_start_date = None;
    long_running.all_day_end_date_exclusive = None;
    long_running.start = local_midnight_in(&seed.clock.zone(), date(2026, 7, 20));
    long_running.end = local_midnight_in(&seed.clock.zone(), date(2026, 9, 2));
    let mut other = long_running.clone();
    other.id = "august-neighbour".into();
    other.start = local_midnight_in(&seed.clock.zone(), today) + SignedDuration::from_hours(9);
    other.end = other.start + SignedDuration::from_hours(1);

    let snapshot = Snapshot {
        calendars: seed.snapshot.calendars,
        events: vec![long_running.clone(), other.clone()],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(seed.clock.zoned_now().timestamp()),
    };
    let mut app = App::new_for_test(Config::default(), snapshot, today);
    assert_eq!(
        app.active_date, today,
        "fresh startup uses the injected local date"
    );
    assert!(app.select_visible_event_id(&long_running.id));

    for view in [Zoom::Days(7), Zoom::Month, Zoom::Agenda, Zoom::Days(1)] {
        let _ = app.zoom_to(view);
        assert_eq!(app.active_date, today, "{view:?} must keep its date anchor");
        assert_eq!(
            app.selected_event_ref().map(|event| event.id.as_str()),
            Some(long_running.id.as_str()),
            "{view:?} may retain focus, but focus must not replace the date anchor"
        );
    }

    app.zoom = Zoom::Month;
    assert_eq!(app.active_date.month(), 8, "Month is August, not July");
    app.zoom = Zoom::Agenda;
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
        updated_at: Some(seed.clock.zoned_now().timestamp()),
    }));
    assert_eq!(
        app.active_date, today,
        "removing focus cannot move the date"
    );
    assert!(app.selected_event_ref().is_none());

    let _ = app.go_to_today_at(today);
    for view in [Zoom::Days(1), Zoom::Days(7), Zoom::Month, Zoom::Agenda] {
        app.set_zoom(view);
        assert_eq!(
            app.active_date, today,
            "Today anchors {view:?} deterministically"
        );
    }
}

#[tokio::test]
async fn month_hidden_selection_and_pointer_hit_restore_the_same_event_in_day() {
    let (mut app, _) = app_with_mock_events().await;
    let day = date(2026, 9, 10);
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
    app.zoom = Zoom::Month;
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
    let _ = app.zoom_to(Zoom::Days(1));
    assert_eq!(app.active_date, day);
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some(hidden_id.as_str())
    );

    // The selected box covers the boxes under it. Without a selection, a click reaches the
    // first occurrence.
    app.selected_event = usize::MAX;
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
    let _ = app.zoom_to(Zoom::Days(7));
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some("month-occurrence-0")
    );
}

#[test]
fn month_period_move_keeps_the_date_when_the_month_is_out_of_range() {
    let mut app = App::with_clock(
        Config::default(),
        Snapshot::default(),
        Clock::Fixed(zoned(&berlin(), date(2026, 9, 10).at(10, 0, 0, 0))),
    );
    app.zoom = Zoom::Month;

    app.active_date = Date::MAX;
    app.navigate_period(1);
    assert_eq!(app.active_date, Date::MAX);

    app.active_date = Date::MIN;
    app.navigate_period(-1);
    assert_eq!(app.active_date, Date::MIN);

    // In range, the same move changes the date by one month.
    app.active_date = date(2026, 9, 10);
    app.navigate_period(-1);
    assert_eq!(app.active_date, date(2026, 8, 10));
    app.navigate_period(1);
    app.navigate_period(1);
    assert_eq!(app.active_date, date(2026, 10, 10));
}

#[test]
fn day_and_period_moves_stay_inside_the_years_of_the_date_jump() {
    let mut app = App::with_clock(
        Config::default(),
        Snapshot::default(),
        Clock::Fixed(zoned(&berlin(), date(2026, 9, 10).at(10, 0, 0, 0))),
    );
    for zoom in [Zoom::Days(1), Zoom::Month, Zoom::Year] {
        app.zoom = zoom;
        for (edge, outward) in [(date(2069, 12, 31), 1), (date(1970, 1, 1), -1)] {
            app.active_date = edge;
            app.navigate_date(outward);
            assert_eq!(app.active_date, edge, "{zoom:?} day move");
            app.navigate_period(outward);
            assert_eq!(app.active_date, edge, "{zoom:?} period move");
            app.navigate_date(-outward);
            assert_ne!(app.active_date, edge, "{zoom:?} inward day move");
        }
    }
}

#[test]
fn the_year_cell_moves_stay_inside_the_years_of_the_date_jump() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.fit_zoom_to_frame(120, 40);
    app.zoom = Zoom::Year;
    for (edge, outward) in [
        (date(2069, 12, 31), ['l', 'j']),
        (date(1970, 1, 1), ['h', 'k']),
    ] {
        for pressed in outward {
            app.active_date = edge;
            assert!(app.handle_key(key(pressed)).is_some());
            assert_eq!(app.active_date, edge, "{pressed} at {edge}");
        }
    }
    // Inside the range, the move to the next year still works.
    app.active_date = date(2068, 12, 31);
    assert!(app.handle_key(key('l')).is_some());
    assert_eq!(app.active_date, date(2069, 1, 1));
}

/// The Monday of the week of `FORTNIGHT_DAY`, the first day of its Fortnight.
const FORTNIGHT_MONDAY: Date = date(2026, 11, 2);

/// Gives a Fortnight app on Thursday, November 5, 2026, with Monday as the week start.
fn fortnight_app() -> App {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.config.week_start = "monday".into();
    app.active_date = FORTNIGHT_MONDAY + 3.days();
    app.set_zoom(Zoom::Fortnight);
    app
}

#[test]
fn the_fortnight_keeps_its_start_while_the_date_stays_in_its_two_weeks() {
    let mut app = fortnight_app();
    assert_eq!(app.view_date_range().0, FORTNIGHT_MONDAY);
    // `j` moves the date into the lower grid, and the grids stay.
    app.handle_key(key('j'));
    assert_eq!(app.active_date, FORTNIGHT_MONDAY + 10.days());
    assert_eq!(app.view_date_range().0, FORTNIGHT_MONDAY);
    for _ in 0..3 {
        app.handle_key(key('l'));
    }
    assert_eq!(app.active_date, FORTNIGHT_MONDAY + 13.days());
    assert_eq!(app.view_date_range().0, FORTNIGHT_MONDAY);
    // A click on a day of the lower grid moves no grid either.
    app.select_date(FORTNIGHT_MONDAY + 8.days());
    assert_eq!(app.view_date_range().0, FORTNIGHT_MONDAY);
}

#[test]
fn the_fortnight_moves_by_one_week_when_the_date_leaves_it_by_less_than_a_week() {
    let mut app = fortnight_app();
    app.select_date(FORTNIGHT_MONDAY + 13.days());
    // Below the lower grid: the lower week becomes the upper week.
    app.handle_key(key('l'));
    assert_eq!(app.active_date, FORTNIGHT_MONDAY + 14.days());
    assert_eq!(app.view_date_range().0, FORTNIGHT_MONDAY + 7.days());
    // Above the upper grid: the upper week becomes the lower week.
    app.select_date(FORTNIGHT_MONDAY + 7.days());
    app.handle_key(key('k'));
    assert_eq!(app.active_date, FORTNIGHT_MONDAY);
    assert_eq!(app.view_date_range().0, FORTNIGHT_MONDAY);
    app.handle_key(key('h'));
    assert_eq!(app.view_date_range().0, FORTNIGHT_MONDAY - 7.days());
}

#[test]
fn the_fortnight_aligns_to_the_week_of_a_date_farther_away() {
    let mut app = App::with_clock(
        Config::default(),
        Snapshot::default(),
        Clock::Fixed(zoned(&berlin(), date(2026, 12, 18).at(10, 0, 0, 0))),
    );
    app.config.week_start = "monday".into();
    app.active_date = FORTNIGHT_MONDAY + 3.days();
    app.set_zoom(Zoom::Fortnight);
    // Friday, December 18 lies weeks after the Fortnight: it starts on Monday, December 14.
    app.go_to_today_at(app.clock.today());
    assert_eq!(app.view_date_range().0, date(2026, 12, 14));
    app.select_date(FORTNIGHT_MONDAY + 1.day());
    assert_eq!(app.view_date_range().0, FORTNIGHT_MONDAY);
    // A zoom into the Fortnight from a level far away aligns to the week of the date too.
    app.set_zoom(Zoom::Month);
    app.active_date = date(2027, 3, 3);
    app.set_zoom(Zoom::Fortnight);
    assert_eq!(app.view_date_range().0, date(2027, 3, 1));
    // A new week start realigns a stored start.
    app.config.week_start = "sunday".into();
    assert_eq!(app.view_date_range().0, date(2027, 2, 28));
}

#[test]
fn h_and_l_move_the_fortnight_by_its_fourteen_days_and_keep_the_grid_of_the_date() {
    let mut app = fortnight_app();
    app.select_date(FORTNIGHT_MONDAY + 10.days());
    app.handle_key(key('L'));
    assert_eq!(app.active_date, FORTNIGHT_MONDAY + 24.days());
    assert_eq!(app.view_date_range().0, FORTNIGHT_MONDAY + 14.days());
    app.handle_key(key('H'));
    app.handle_key(key('H'));
    assert_eq!(app.active_date, FORTNIGHT_MONDAY - 4.days());
    assert_eq!(app.view_date_range().0, FORTNIGHT_MONDAY - 14.days());
}

#[test]
fn a_manual_scroll_stays_while_the_date_moves_inside_the_fortnight() {
    let mut app = fortnight_app();
    app.refresh_auto_timeline_viewport();
    let day_start = app.timeline_start_minute;
    app.handle_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
    let scrolled = app.timeline_start_minute;
    assert_ne!(scrolled, day_start);
    for character in ['l', 'h', 'j', 'k'] {
        app.handle_key(key(character));
        app.refresh_auto_timeline_viewport();
        assert_eq!(app.timeline_start_minute, scrolled, "{character}");
    }
    // A move out of the shown days starts at the day start again.
    app.handle_key(key('j'));
    app.handle_key(key('j'));
    app.refresh_auto_timeline_viewport();
    assert_eq!(app.timeline_start_minute, day_start);
    // `L` always shows other days.
    app.handle_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
    app.handle_key(key('L'));
    app.refresh_auto_timeline_viewport();
    assert_eq!(app.timeline_start_minute, day_start);
}

#[test]
fn the_month_range_holds_the_week_rows_that_the_grid_draws() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.zoom = Zoom::Month;
    // (active date, week rows): February 2027 starts on a Monday. January 2026 starts on a
    // Thursday, and August 2026 on a Saturday. The week starts on Monday.
    let cases = [((2027, 2, 10), 4), ((2026, 1, 10), 5), ((2026, 8, 10), 6)];
    for ((year, month, day), rows) in cases {
        app.active_date = date(year, month, day);
        let (start, end) = app.view_date_range();
        assert_eq!(i64::from((end - start).get_days()), rows * 7, "{month}");
        let layout =
            crate::layout::day_grid_layout(&app, ratatui::layout::Rect::new(0, 0, 120, 40))
                .unwrap();
        assert_eq!(
            i64::try_from(layout.cells.len()).unwrap(),
            rows * 7,
            "{month}"
        );
        assert_eq!(
            layout.cells.last().unwrap().date,
            end - SignedDuration::from_hours(24)
        );
    }
}
