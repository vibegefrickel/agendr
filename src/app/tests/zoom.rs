use super::*;
use crate::{
    app::test_support::{FIXED_DAY, app_on_fixed_day},
    hit_test::{CalendarMonthCell, ScreenRect, TimelineHitGeometry, YearHitGeometry},
    input::{PointerButton, PointerPosition},
    range::RangeReason,
};

/// Gives an app without events on `FIXED_DAY` at the start zoom.
fn zoom_app() -> App {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.active_date = FIXED_DAY;
    app
}

/// Presses a key. If the key loads a range, gives the visible range of the request.
fn press_range(app: &mut App, character: char) -> Option<(NaiveDate, NaiveDate)> {
    match app.handle_key(key(character)) {
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(request))) => request
            .all_day_range
            .map(|range| (range.start_date, range.end_date_exclusive)),
        _ => None,
    }
}

#[test]
fn the_start_zoom_is_seven_days() {
    assert_eq!(zoom_app().zoom, Zoom::Days(7));
}

#[test]
fn plus_and_equals_zoom_out_and_minus_zooms_in_with_a_new_range() {
    let mut app = zoom_app();
    assert_eq!(
        press_range(&mut app, '+'),
        Some((FIXED_DAY, FIXED_DAY + Duration::days(9)))
    );
    assert_eq!(app.zoom, Zoom::Days(9));
    assert!(press_range(&mut app, '=').is_some());
    assert_eq!(app.zoom, Zoom::Days(11));
    assert_eq!(
        press_range(&mut app, '-'),
        Some((FIXED_DAY, FIXED_DAY + Duration::days(9)))
    );
    assert_eq!(app.zoom, Zoom::Days(9));
    assert_eq!(app.active_date, FIXED_DAY);
}

#[test]
fn plus_reaches_the_years_on_a_large_terminal_and_stops_there() {
    let mut app = zoom_app();
    app.fit_zoom_to_frame(160, 50);
    let mut presses = 0;
    while app.zoom != Zoom::Years {
        assert!(press_range(&mut app, '+').is_some(), "{:?}", app.zoom);
        presses += 1;
    }
    // Days(9) and Days(11), then the Fortnight, the Month, the Year and the Years.
    assert_eq!(presses, 6);
    assert!(app.handle_key(key('+')).is_none());
    assert_eq!(app.zoom, Zoom::Years);
    assert_eq!(app.status(), None);
}

#[test]
fn plus_skips_the_wide_day_levels_and_stops_at_the_last_level_that_fits() {
    let mut app = zoom_app();
    // The content of an 80x24 frame is 78x22: Days(11) is the widest day level that fits.
    app.fit_zoom_to_frame(80, 24);
    for _ in 0..2 {
        assert!(press_range(&mut app, '+').is_some());
    }
    assert_eq!(app.zoom, Zoom::Days(11));
    assert!(press_range(&mut app, '+').is_some());
    assert_eq!(app.zoom, Zoom::Fortnight);
    assert!(app.handle_key(key('+')).is_none());
    assert_eq!(app.zoom, Zoom::Fortnight);
    assert_eq!(
        status_text(&app),
        Some("The terminal is too small for the Month level")
    );
}

#[test]
fn a_zoom_key_skips_only_the_day_levels_that_do_not_fit() {
    let mut app = zoom_app();
    app.zoom = Zoom::Days(7);
    // The content of a 72x30 frame is 70 columns wide. Days(9) fits, and Days(11) needs 73.
    // The Fortnight and the Month fit again.
    app.fit_zoom_to_frame(72, 30);
    assert!(press_range(&mut app, '+').is_some());
    assert_eq!(app.zoom, Zoom::Days(9));
    assert!(press_range(&mut app, '+').is_some());
    assert_eq!(app.zoom, Zoom::Fortnight);
    assert!(press_range(&mut app, '+').is_some());
    assert_eq!(app.zoom, Zoom::Month);
    // A zoom in from the Fortnight skips Days(11) too, and a wider frame reaches it.
    assert!(press_range(&mut app, '-').is_some());
    assert!(press_range(&mut app, '-').is_some());
    assert_eq!(app.zoom, Zoom::Days(9));
    app.zoom = Zoom::Fortnight;
    app.fit_zoom_to_frame(120, 40);
    assert!(press_range(&mut app, '-').is_some());
    assert_eq!(app.zoom, Zoom::Days(11));
}

#[test]
fn the_sidebar_narrows_the_content_that_the_zoom_keys_measure() {
    let mut app = zoom_app();
    app.zoom = Zoom::Days(11);
    app.fit_zoom_to_frame(120, 40);
    assert_eq!(app.zoom, Zoom::Days(11));
    // The sidebar takes 28 columns of 120. The content of 90 columns still holds Days(11).
    app.sidebar_visible = true;
    app.fit_zoom_to_frame(120, 40);
    assert_eq!(app.zoom, Zoom::Days(11));
    // At 100 columns, the content of 70 columns holds Days(9).
    app.fit_zoom_to_frame(100, 40);
    assert_eq!(app.zoom, Zoom::Days(9));
}

#[test]
fn minus_goes_back_to_the_agenda_and_stops_there() {
    let mut app = zoom_app();
    for _ in 0..3 {
        assert!(press_range(&mut app, '-').is_some());
    }
    assert_eq!(app.zoom, Zoom::Agenda);
    assert!(app.handle_key(key('-')).is_none());
    assert_eq!(app.zoom, Zoom::Agenda);

    // A terminal below the Agenda minimum keeps the time grid.
    app.zoom = Zoom::Days(3);
    app.fit_zoom_to_frame(30, 20);
    assert!(app.handle_key(key('-')).is_none());
    assert_eq!(app.zoom, Zoom::Days(3));
    assert_eq!(
        status_text(&app),
        Some("The terminal is too small for the Agenda level")
    );
}

#[test]
fn a_resize_zooms_in_to_the_nearest_level_that_fits() {
    let mut app = zoom_app();
    app.zoom = Zoom::Year;
    let range_before = app.view_range();
    app.fit_zoom_to_frame(80, 24);
    assert_eq!(app.zoom, Zoom::Fortnight);
    assert!(matches!(
        app.range_request_after_change(range_before),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));

    app.zoom = Zoom::Month;
    app.fit_zoom_to_frame(100, 20);
    assert_eq!(app.zoom, Zoom::Fortnight);

    app.zoom = Zoom::Days(11);
    app.fit_zoom_to_frame(70, 24);
    assert_eq!(app.zoom, Zoom::Days(9));

    // A level that fits stays, and a frame where no level fits keeps the zoom.
    app.zoom = Zoom::Fortnight;
    app.fit_zoom_to_frame(200, 60);
    assert_eq!(app.zoom, Zoom::Fortnight);
    app.zoom = Zoom::Days(3);
    app.fit_zoom_to_frame(10, 5);
    assert_eq!(app.zoom, Zoom::Days(3));
}

#[test]
fn each_level_requests_its_own_range_and_reason() {
    let mut app = zoom_app();
    let cases = [
        (Zoom::Agenda, 1, RangeReason::VisibleDay),
        (Zoom::Days(1), 1, RangeReason::VisibleDay),
        (Zoom::Days(5), 5, RangeReason::VisibleWeek),
        (Zoom::Days(11), 11, RangeReason::VisibleWeek),
    ];
    for (zoom, days, reason) in cases {
        app.zoom = zoom;
        let request = app.visible_range_request();
        assert_eq!(
            request.all_day_range,
            Some(CalendarDateRange {
                start_date: FIXED_DAY,
                end_date_exclusive: FIXED_DAY + Duration::days(days),
            }),
            "{zoom:?}"
        );
        assert_eq!(request.reason, reason, "{zoom:?}");
    }

    // The Fortnight starts at the Monday of the active date, a Thursday.
    app.zoom = Zoom::Fortnight;
    let request = app.visible_range_request();
    let monday = FIXED_DAY - Duration::days(3);
    assert_eq!(
        request.all_day_range,
        Some(CalendarDateRange {
            start_date: monday,
            end_date_exclusive: monday + Duration::days(14),
        })
    );
    assert_eq!(request.reason, RangeReason::VisibleMonth);
    app.config.week_start = "sunday".into();
    assert_eq!(app.view_date_range().0, monday - Duration::days(1));
    app.config.week_start = "monday".into();

    // The Year asks for the month of the active date.
    app.zoom = Zoom::Year;
    let request = app.visible_range_request();
    assert_eq!(
        request.all_day_range,
        Some(CalendarDateRange {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 1).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 10, 1).unwrap(),
        })
    );
    assert_eq!(request.reason, RangeReason::VisibleMonth);
}

#[test]
fn the_period_keys_move_by_a_month_or_a_year_on_the_calendar_levels() {
    let mut app = zoom_app();
    for (zoom, character, expected) in [
        (Zoom::Month, 'L', (2026, 10, 10)),
        (Zoom::Month, 'H', (2026, 8, 10)),
        (Zoom::Year, 'L', (2027, 9, 10)),
        (Zoom::Year, 'H', (2025, 9, 10)),
    ] {
        app.zoom = zoom;
        app.active_date = FIXED_DAY;
        assert!(press_range(&mut app, character).is_some());
        let (year, month, day) = expected;
        assert_eq!(
            app.active_date,
            NaiveDate::from_ymd_opt(year, month, day).unwrap(),
            "{zoom:?} {character}"
        );
    }
}

#[test]
fn enter_in_the_year_zooms_to_seven_days_from_the_active_date() {
    let mut app = zoom_app();
    app.zoom = Zoom::Year;
    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.zoom, Zoom::Days(7));
    assert_eq!(app.active_date, FIXED_DAY);
}

/// Gives the IDs of the events of `day` in the order of the time grid. The all-day lanes come
/// first, then the timed events, each group by start. It reads the snapshot, not
/// `visible_events()`.
fn drawn_day_events(app: &App, day: NaiveDate) -> Vec<String> {
    let zone = app.clock.zone();
    let (mut all_day, mut timed): (Vec<&Event>, Vec<&Event>) = app
        .snapshot
        .events
        .iter()
        .filter(|event| event.occurs_on_in(&zone, day))
        .partition(|event| event.all_day);
    all_day.sort_by_key(|event| (event.start, event.end));
    timed.sort_by_key(|event| (event.start, event.end));
    all_day
        .into_iter()
        .chain(timed)
        .map(|event| event.id.clone())
        .collect()
}

/// Moves the start of the all-day events of the day to UTC midnight, as some providers store
/// them. Adds a timed event at 00:30 local time. The timed event starts first, but the time
/// grid draws it after the all-day lanes. The order by start then differs from the order of
/// the grid.
fn add_timed_event_before_all_day(app: &mut App) {
    let zone = app.clock.zone();
    let mut early = app
        .snapshot
        .events
        .iter()
        .find(|event| !event.all_day && event.occurs_on_in(&zone, FIXED_DAY))
        .expect("the fixture needs a timed event on the day")
        .clone();
    early.id = "early-timed".into();
    early.start = local_midnight_in(&zone, FIXED_DAY) + Duration::minutes(30);
    early.end = early.start + Duration::minutes(15);
    let mut all_day_count = 0;
    for event in &mut app.snapshot.events {
        if event.all_day && event.occurs_on_in(&zone, FIXED_DAY) {
            let date = event
                .all_day_start_date
                .expect("an all-day event has a date");
            event.start = date.and_time(chrono::NaiveTime::MIN).and_utc();
            event.end = event.start + Duration::days(1);
            assert!(early.start < event.start, "{event:?}");
            all_day_count += 1;
        }
    }
    assert!(all_day_count > 0, "the fixture needs an all-day event");
    app.snapshot.events.push(early);
}

#[tokio::test]
async fn tab_in_the_time_grid_cycles_the_events_of_the_active_date() {
    let mut app = app_on_fixed_day().await;
    add_timed_event_before_all_day(&mut app);
    app.zoom = Zoom::Days(7);
    let zone = app.clock.zone();
    assert!(
        app.visible_events()
            .iter()
            .any(|event| !event.occurs_on_in(&zone, FIXED_DAY)),
        "the test needs an event on another day"
    );
    let expected = drawn_day_events(&app, FIXED_DAY);
    assert!(expected.len() >= 2, "the test needs two events on the day");
    app.clear_event_selection();

    let tab = KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE);
    let mut seen = Vec::new();
    for _ in 0..expected.len() {
        assert!(app.handle_key(tab).is_none());
        seen.push(app.selected_event_ref().unwrap().id.clone());
    }
    assert_eq!(seen, expected);
    // The next Tab wraps to the first event, and Shift-Tab goes back.
    app.handle_key(tab);
    assert_eq!(app.selected_event_ref().unwrap().id, expected[0]);
    app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
    assert_eq!(
        &app.selected_event_ref().unwrap().id,
        expected.last().unwrap()
    );
    assert_eq!(app.active_date, FIXED_DAY);
}

#[tokio::test]
async fn j_walks_the_events_of_the_active_date_and_page_keys_scroll_only_the_time_grid() {
    let mut app = app_on_fixed_day().await;
    add_timed_event_before_all_day(&mut app);
    app.zoom = Zoom::Days(7);
    let day_events = drawn_day_events(&app, FIXED_DAY);
    app.clear_event_selection();
    // `j` and `k` walk the events of the active date and stop at both ends.
    let mut seen = Vec::new();
    for _ in 0..=day_events.len() {
        assert!(app.handle_key(key('j')).is_none());
        seen.push(app.selected_event_ref().unwrap().id.clone());
    }
    let mut expected = day_events.clone();
    expected.push(day_events.last().unwrap().clone());
    assert_eq!(seen, expected);
    for _ in 0..=day_events.len() {
        app.handle_key(KeyEvent::new(KeyCode::Up, KeyModifiers::NONE));
    }
    assert_eq!(app.selected_event_ref().unwrap().id, day_events[0]);
    assert_eq!(app.active_date, FIXED_DAY);

    let page_down = KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE);
    for zoom in [Zoom::Agenda, Zoom::Month, Zoom::Year, Zoom::Years] {
        app.zoom = zoom;
        let start = app.timeline_start_minute;
        app.handle_key(page_down);
        assert_eq!(app.timeline_start_minute, start, "{zoom:?}");
    }
    // The Fortnight grids share the viewport, so one key scrolls both.
    for zoom in [Zoom::Days(3), Zoom::Fortnight] {
        app.zoom = zoom;
        let start = app.timeline_start_minute;
        app.handle_key(page_down);
        assert_eq!(app.timeline_start_minute, start + 120, "{zoom:?}");
    }

    // The Year and the Years have no events, so Tab selects nothing there.
    for zoom in [Zoom::Year, Zoom::Years] {
        app.zoom = zoom;
        app.clear_event_selection();
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(app.selected_event_ref(), None, "{zoom:?}");
    }
}

#[test]
fn a_and_i_open_the_insert_line() {
    let mut app = zoom_app();
    for key in ['a', 'i'] {
        app.handle_key(KeyEvent::new(KeyCode::Char(key), KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::InsertLine, "key {key}");
        app.close_all_modals();
    }
}

#[test]
fn the_palette_zoom_commands_run_the_zoom_keys() {
    let mut app = zoom_app();
    assert!(app.execute_palette(PaletteCommand::ZoomOut).is_some());
    assert_eq!(app.zoom, Zoom::Days(9));
    assert!(app.execute_palette(PaletteCommand::ZoomIn).is_some());
    assert_eq!(app.zoom, Zoom::Days(7));
    assert!(app.execute_palette(PaletteCommand::InsertEvent).is_none());
    assert_eq!(app.mode(), Mode::InsertLine);
}

#[test]
fn j_and_k_in_the_year_move_to_the_day_below_and_above_on_the_screen() {
    let mut app = zoom_app();
    app.fit_zoom_to_frame(120, 40);
    app.zoom = Zoom::Year;
    let date = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
    app.active_date = date(1, 25);
    // The last Sunday of January has no row below in its block. The day below on the screen is
    // the first Sunday of April, the block under January. A week later is 1 February.
    assert!(app.handle_key(key('j')).is_some());
    assert_eq!(app.active_date, date(4, 5));
    assert!(app.handle_key(key('k')).is_some());
    assert_eq!(app.active_date, date(1, 25));
}

#[test]
fn j_in_the_year_goes_on_in_the_next_year_in_the_same_column() {
    let mut app = zoom_app();
    app.fit_zoom_to_frame(120, 40);
    app.zoom = Zoom::Year;
    let last_sunday = NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
    app.active_date = last_sunday;
    // December is the last block of its column. The next year goes on at the top of that
    // column, in March.
    assert!(app.handle_key(key('j')).is_some());
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(2027, 3, 7).unwrap()
    );
    assert!(app.handle_key(key('k')).is_some());
    assert_eq!(app.active_date, last_sunday);
}

#[test]
fn h_and_l_in_the_year_follow_the_reading_order_of_the_screen() {
    let mut app = zoom_app();
    app.fit_zoom_to_frame(120, 40);
    app.zoom = Zoom::Year;
    let date = |month, day| NaiveDate::from_ymd_opt(2026, month, day).unwrap();
    app.active_date = date(1, 4);
    // Sunday 4 January ends the first row of January. The cell right of it is the first row of
    // February, which holds only 1 February. The next day, 5 January, starts the next row.
    assert!(app.handle_key(key('l')).is_some());
    assert_eq!(app.active_date, date(2, 1));
    assert!(app.handle_key(key('h')).is_some());
    assert_eq!(app.active_date, date(1, 4));
    // At the first day of the year, h goes on at the last cell of the previous year.
    app.active_date = date(1, 1);
    assert!(app.handle_key(key('h')).is_some());
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(2025, 12, 31).unwrap()
    );
    assert!(app.handle_key(key('l')).is_some());
    assert_eq!(app.active_date, date(1, 1));
}

#[test]
fn j_in_the_year_moves_by_a_week_before_the_first_frame() {
    let mut app = zoom_app();
    app.zoom = Zoom::Year;
    app.active_date = NaiveDate::from_ymd_opt(2026, 1, 25).unwrap();
    assert!(app.handle_key(key('j')).is_some());
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(2026, 2, 1).unwrap()
    );
}

#[test]
fn the_years_keys_move_by_a_year_along_a_row_and_by_a_decade_across_the_rows() {
    let mut app = zoom_app();
    app.zoom = Zoom::Years;
    let date = |year| NaiveDate::from_ymd_opt(year, 11, 8).unwrap();
    app.active_date = date(1985);
    let steps = [
        (key('l'), 1986),
        (KeyEvent::new(KeyCode::Right, KeyModifiers::NONE), 1987),
        (key('h'), 1986),
        (KeyEvent::new(KeyCode::Left, KeyModifiers::NONE), 1985),
        (key('j'), 1995),
        (KeyEvent::new(KeyCode::Down, KeyModifiers::NONE), 2005),
        (key('k'), 1995),
        (KeyEvent::new(KeyCode::Up, KeyModifiers::NONE), 1985),
        (key('L'), 1995),
        (key('H'), 1985),
    ];
    for (pressed, year) in steps {
        assert!(app.handle_key(pressed).is_some(), "{pressed:?}");
        assert_eq!(app.active_date, date(year), "{pressed:?}");
        assert_eq!(app.zoom, Zoom::Years);
    }
}

#[test]
fn the_years_keys_stop_at_1970_and_2069_and_keep_a_leap_day_in_range() {
    let mut app = zoom_app();
    app.zoom = Zoom::Years;
    app.active_date = NaiveDate::from_ymd_opt(1975, 6, 1).unwrap();
    app.handle_key(key('k'));
    assert_eq!(app.active_date.year(), 1970);
    app.handle_key(key('h'));
    assert_eq!(app.active_date.year(), 1970);
    app.active_date = NaiveDate::from_ymd_opt(2064, 2, 29).unwrap();
    app.handle_key(key('j'));
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(2069, 2, 28).unwrap()
    );
    app.handle_key(key('l'));
    assert_eq!(app.active_date.year(), 2069);
}

#[test]
fn a_zoom_out_to_the_years_moves_a_year_outside_the_grid_to_the_nearest_edge() {
    for (year, clamped) in [(2070, 2069), (2100, 2069), (1960, 1970)] {
        let mut app = zoom_app();
        app.fit_zoom_to_frame(160, 50);
        app.zoom = Zoom::Year;
        app.active_date = NaiveDate::from_ymd_opt(year, 3, 5).unwrap();
        let Some((start, _)) = press_range(&mut app, '+') else {
            panic!("+ loads the range of the Years");
        };
        assert_eq!(app.zoom, Zoom::Years);
        let date = NaiveDate::from_ymd_opt(clamped, 3, 5).unwrap();
        assert_eq!(app.active_date, date, "{year}");
        assert_eq!(start, NaiveDate::from_ymd_opt(clamped, 3, 1).unwrap());
    }
}

#[test]
fn a_date_jump_in_the_years_stays_in_the_grid() {
    let mut app = zoom_app();
    app.zoom = Zoom::Years;
    let jumped = NaiveDate::from_ymd_opt(2100, 2, 28).unwrap();
    assert!(app.execute_action(UserAction::GoToDate(jumped)).is_some());
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(2069, 2, 28).unwrap()
    );
    // Outside the Years, the date jump keeps every year.
    app.zoom = Zoom::Year;
    app.execute_action(UserAction::GoToDate(jumped));
    assert_eq!(app.active_date, jumped);
}

#[test]
fn the_period_move_of_the_years_moves_a_decade_and_stops_at_the_grid_edge() {
    let mut app = zoom_app();
    app.zoom = Zoom::Years;
    app.active_date = NaiveDate::from_ymd_opt(2065, 6, 1).unwrap();
    app.navigate_period(-1);
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(2055, 6, 1).unwrap()
    );
    app.navigate_period(1);
    app.navigate_period(1);
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(2069, 6, 1).unwrap()
    );
}

#[test]
fn a_click_on_a_years_cell_with_the_sidebar_hits_the_drawn_cell() {
    let mut app = zoom_app();
    app.zoom = Zoom::Years;
    app.sidebar_visible = true;
    app.active_date = NaiveDate::from_ymd_opt(2026, 11, 8).unwrap();
    let area = ratatui::layout::Rect::new(0, 0, 120, 40);
    let content = crate::layout::FrameLayout::new(area, true).content;
    let cell = crate::layout::years_layout(content)
        .unwrap()
        .cells
        .into_iter()
        .find(|cell| cell.year == 1981)
        .unwrap()
        .rect;
    let geometry = crate::layout::calendar_hit_geometry(&app, area).unwrap();
    let action = app.handle_pointer_with_hit_test(
        pointer_at(cell.x, cell.y, PointerAction::Press),
        Some(&geometry),
    );
    assert_eq!(action, None);
    assert_eq!(app.zoom, Zoom::Year);
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(1981, 11, 8).unwrap()
    );
}

#[test]
fn enter_in_the_years_opens_the_year_of_the_selected_year_on_the_same_day() {
    let mut app = zoom_app();
    app.zoom = Zoom::Years;
    app.active_date = NaiveDate::from_ymd_opt(1981, 9, 10).unwrap();
    let Some(AppCommand::Worker(WorkerCommand::EnsureRange(request))) =
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
    else {
        panic!("Enter loads the range of the Year");
    };
    assert_eq!(app.zoom, Zoom::Year);
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(1981, 9, 10).unwrap()
    );
    assert_eq!(
        request.all_day_range.map(|range| range.start_date),
        NaiveDate::from_ymd_opt(1981, 9, 1)
    );
    // `-` also steps back to the Year.
    app.zoom = Zoom::Years;
    assert!(app.handle_key(key('-')).is_some());
    assert_eq!(app.zoom, Zoom::Year);
}

#[test]
fn a_click_on_a_years_cell_opens_the_year_of_its_date() {
    let mut app = zoom_app();
    app.zoom = Zoom::Years;
    let target = NaiveDate::from_ymd_opt(1981, 9, 10).unwrap();
    let geometry = CalendarHitGeometry::Years(YearHitGeometry {
        cells: vec![CalendarMonthCell {
            date: target,
            rect: ScreenRect::new(10, 10, 6, 1),
        }],
    });
    let range_before = app.view_range();
    let action = app.handle_pointer_with_hit_test(
        PointerEvent {
            position: Some(PointerPosition { x: 12, y: 10 }),
            button: Some(PointerButton::Primary),
            action: PointerAction::Press,
        },
        Some(&geometry),
    );
    assert_eq!(action, None);
    assert_eq!(app.zoom, Zoom::Year);
    assert_eq!(app.active_date, target);
    assert!(app.range_request_after_change(range_before).is_some());
}

#[test]
fn a_click_on_a_year_cell_selects_its_date_and_loads_its_month() {
    let mut app = zoom_app();
    app.zoom = Zoom::Year;
    let target = NaiveDate::from_ymd_opt(2026, 12, 24).unwrap();
    let geometry = CalendarHitGeometry::Year(YearHitGeometry {
        cells: vec![CalendarMonthCell {
            date: target,
            rect: ScreenRect::new(10, 10, 3, 1),
        }],
    });
    let range_before = app.view_range();
    let action = app.handle_pointer_with_hit_test(
        PointerEvent {
            position: Some(PointerPosition { x: 11, y: 10 }),
            button: Some(PointerButton::Primary),
            action: PointerAction::Press,
        },
        Some(&geometry),
    );
    assert_eq!(action, None);
    assert_eq!(app.active_date, target);
    assert_eq!(app.drag_session.event_id, None);
    assert!(app.range_request_after_change(range_before).is_some());
}

/// Gives a pointer event of the primary button at a point.
fn pointer_at(x: u16, y: u16, action: PointerAction) -> PointerEvent {
    PointerEvent {
        position: Some(PointerPosition { x, y }),
        button: Some(PointerButton::Primary),
        action,
    }
}

/// Gives a Fortnight app with a timed event on the Wednesday of the lower grid. The result
/// also holds the drawn geometry and the top left point of the event.
async fn fortnight_with_second_row_event() -> (App, CalendarHitGeometry, (u16, u16)) {
    let mut app = app_on_fixed_day().await;
    let template = app.snapshot.events[0].clone();
    let wednesday = FIXED_DAY + Duration::days(6);
    let mut event = timeline_event(&template, wednesday, 10 * 60, 11 * 60, "second-row");
    event.id = "second-row".into();
    app.snapshot.events.push(event);
    app.zoom = Zoom::Fortnight;
    let area = ratatui::layout::Rect::new(0, 0, 160, 50);
    let geometry = crate::layout::calendar_hit_geometry(&app, area).unwrap();
    let region = fortnight_grids(&geometry)[1]
        .event_regions
        .iter()
        .find(|region| region.event_id == "second-row")
        .unwrap();
    let point = (region.rect.x, region.rect.y);
    (app, geometry, point)
}

/// Gives the two time grids of a Fortnight geometry, from top to bottom.
fn fortnight_grids(geometry: &CalendarHitGeometry) -> &[TimelineHitGeometry] {
    let CalendarHitGeometry::Fortnight(grids) = geometry else {
        panic!("the Fortnight uses two time grids");
    };
    assert_eq!(grids.len(), 2);
    grids
}

/// Gives the point of the 14:00 row in the day column of `date`.
fn slot_point(grid: &TimelineHitGeometry, date: NaiveDate) -> (u16, u16) {
    let column = grid
        .day_columns
        .iter()
        .find(|column| column.date == date)
        .unwrap();
    let row = (14 * 60 - grid.viewport.start_minute) / grid.viewport.minutes_per_row;
    (column.rect.x + 1, grid.timed_area.y + row)
}

#[tokio::test]
async fn a_click_in_the_lower_fortnight_grid_selects_the_day_and_keeps_the_grids() {
    let (mut app, geometry, (x, y)) = fortnight_with_second_row_event().await;
    let area = ratatui::layout::Rect::new(0, 0, 160, 50);
    let range = app.view_date_range();
    let wednesday = FIXED_DAY + Duration::days(6);
    app.handle_pointer_with_hit_test(pointer_at(x, y, PointerAction::Press), Some(&geometry));
    // The day of the lower grid becomes the active date at once, because no grid moves.
    assert_eq!(app.active_date, wednesday);
    assert_eq!(
        crate::layout::calendar_hit_geometry(&app, area).as_ref(),
        Some(&geometry)
    );
    app.handle_pointer_with_hit_test(pointer_at(x, y, PointerAction::Release), Some(&geometry));
    assert_eq!(app.active_date, wednesday);
    assert_eq!(app.selected_event_ref().unwrap().id, "second-row");
    assert_eq!(app.view_date_range(), range);
}

#[tokio::test]
async fn a_fortnight_drag_from_the_second_row_lands_on_the_cell_under_the_pointer() {
    let (mut app, geometry, (x, y)) = fortnight_with_second_row_event().await;
    let friday = FIXED_DAY + Duration::days(8);
    let (target_x, target_y) = slot_point(&fortnight_grids(&geometry)[1], friday);
    app.handle_pointer_with_hit_test(pointer_at(x, y, PointerAction::Press), Some(&geometry));
    app.handle_pointer_with_hit_test(
        pointer_at(target_x, target_y, PointerAction::Move),
        Some(&geometry),
    );
    let Some(DragPreview::Timed { proposed_start, .. }) = app.drag_preview() else {
        panic!("the drag shows a timed preview");
    };
    assert_eq!(
        proposed_start.with_timezone(&app.clock.zone()).date_naive(),
        friday
    );
    // A drop applies no deferred date.
    let action = app.handle_pointer_with_hit_test(
        pointer_at(target_x, target_y, PointerAction::Release),
        Some(&geometry),
    );
    assert!(matches!(action, Some(UserAction::MoveEvent { .. })));
    // The press selected the day of the dragged event, and the drop keeps it.
    assert_eq!(app.active_date, FIXED_DAY + Duration::days(6));
}

#[tokio::test]
async fn a_fortnight_drag_moves_an_event_from_the_upper_into_the_lower_grid() {
    let (mut app, _, _) = fortnight_with_second_row_event().await;
    let template = app.snapshot.events[0].clone();
    let mut event = timeline_event(&template, FIXED_DAY, 9 * 60, 10 * 60, "upper");
    event.id = "upper".into();
    app.snapshot.events.push(event);
    let geometry =
        crate::layout::calendar_hit_geometry(&app, ratatui::layout::Rect::new(0, 0, 160, 50))
            .unwrap();
    let grids = fortnight_grids(&geometry);
    let region = grids[0]
        .event_regions
        .iter()
        .find(|region| region.event_id == "upper")
        .unwrap();
    let tuesday = FIXED_DAY + Duration::days(5);
    let (target_x, target_y) = slot_point(&grids[1], tuesday);
    app.handle_pointer_with_hit_test(
        pointer_at(region.rect.x, region.rect.y, PointerAction::Press),
        Some(&geometry),
    );
    app.handle_pointer_with_hit_test(
        pointer_at(target_x, target_y, PointerAction::Move),
        Some(&geometry),
    );
    let Some(DragPreview::Timed { proposed_start, .. }) = app.drag_preview() else {
        panic!("the drag shows a timed preview");
    };
    let start = proposed_start.with_timezone(&app.clock.zone());
    assert_eq!(start.date_naive(), tuesday);
    assert_eq!(
        start.time(),
        chrono::NaiveTime::from_hms_opt(14, 0, 0).unwrap()
    );
    let action = app.handle_pointer_with_hit_test(
        pointer_at(target_x, target_y, PointerAction::Release),
        Some(&geometry),
    );
    let Some(UserAction::MoveEvent { event_id, .. }) = action else {
        panic!("the drop moves the event");
    };
    assert_eq!(event_id, "upper");
    assert_eq!(app.active_date, FIXED_DAY);
}

#[tokio::test]
async fn the_year_level_selects_no_event_for_the_keys_or_the_wheel() {
    let mut app = app_on_fixed_day().await;
    app.zoom = Zoom::Month;
    app.selected_event = 0;
    assert!(app.selected_event_ref().is_some());
    assert!(press_range(&mut app, '+').is_some());
    assert_eq!(app.zoom, Zoom::Year);
    assert_eq!(app.selected_event_ref(), None);
    for key_character in ['e', 'd', 'D'] {
        assert!(app.handle_key(key(key_character)).is_none());
        assert_eq!(app.mode(), Mode::Normal, "{key_character}");
    }
    app.handle_pointer_with_hit_test(
        PointerEvent {
            position: Some(PointerPosition { x: 1, y: 1 }),
            button: None,
            action: PointerAction::Scroll {
                delta_x: 0,
                delta_y: 1,
            },
        },
        None,
    );
    assert_eq!(app.selected_event_ref(), None);
}

#[tokio::test]
async fn the_years_level_selects_no_event_for_the_keys_or_the_wheel() {
    let mut app = app_on_fixed_day().await;
    app.zoom = Zoom::Month;
    app.selected_event = 0;
    assert!(app.selected_event_ref().is_some());
    app.set_zoom(Zoom::Years);
    assert_eq!(app.selected_event_ref(), None);
    for key_character in ['e', 'd', 'D'] {
        assert!(app.handle_key(key(key_character)).is_none());
        assert_eq!(app.mode(), Mode::Normal, "{key_character}");
    }
    app.selected_event = 0;
    app.handle_pointer_with_hit_test(
        PointerEvent {
            position: Some(PointerPosition { x: 1, y: 1 }),
            button: None,
            action: PointerAction::Scroll {
                delta_x: 0,
                delta_y: 1,
            },
        },
        None,
    );
    assert_eq!(app.selected_event, 0);
}

#[tokio::test]
async fn the_wheel_scrolls_both_fortnight_grids_and_keeps_the_selection() {
    let mut app = app_on_fixed_day().await;
    app.zoom = Zoom::Fortnight;
    let selected = app.selected_event;
    let start = app.timeline_start_minute;
    let wheel = |delta_y| PointerEvent {
        position: Some(PointerPosition { x: 1, y: 1 }),
        button: None,
        action: PointerAction::Scroll {
            delta_x: 0,
            delta_y,
        },
    };
    app.handle_pointer_with_hit_test(wheel(1), None);
    assert_eq!(app.timeline_start_minute, start + 60);
    app.handle_pointer_with_hit_test(wheel(-1), None);
    assert_eq!(app.timeline_start_minute, start);
    assert_eq!(app.selected_event, selected);
}

/// Gives the content rect of a frame whose inner area has `columns` and `rows`. The frame rule
/// makes the rect, so a change of the padding fails here and not in the layout tests.
fn content_with_inner(columns: u16, rows: u16) -> ratatui::layout::Rect {
    let content = ratatui::layout::Rect::new(0, 0, columns + 2, rows);
    let inner = crate::layout::content_inner(content);
    assert_eq!((inner.width, inner.height), (columns, rows));
    content
}

#[test]
fn the_month_minimum_size_gives_a_day_grid() {
    let mut app = zoom_app();
    app.zoom = Zoom::Month;
    let (columns, rows) = Zoom::Month.minimum_size();
    assert!(crate::layout::day_grid_layout(&app, content_with_inner(columns, rows)).is_some());
}

#[test]
fn the_year_minimum_size_is_the_smallest_size_that_gives_a_year_layout() {
    let app = zoom_app();
    let (columns, rows) = Zoom::Year.minimum_size();
    let layout = |columns, rows| {
        crate::layout::year_layout_for(&app, FIXED_DAY.year(), content_with_inner(columns, rows))
    };
    assert!(layout(columns, rows).is_some());
    assert!(layout(columns, rows - 1).is_none());
    let (grid_columns, grid_rows) = crate::layout::YEAR_GRID_SIZE;
    assert!(layout(grid_columns, grid_rows + 1).is_some());
    assert!(layout(grid_columns - 1, grid_rows + 1).is_none());
}

#[test]
fn the_years_minimum_size_is_the_smallest_size_that_gives_a_years_layout() {
    let (columns, rows) = Zoom::Years.minimum_size();
    let layout = |columns, rows| crate::layout::years_layout(content_with_inner(columns, rows));
    assert!(layout(columns, rows).is_some());
    let (grid_columns, grid_rows) = crate::layout::YEARS_GRID_SIZE;
    assert!(layout(grid_columns, grid_rows + 1).is_some());
    assert!(layout(grid_columns - 1, grid_rows + 1).is_none());
    assert!(layout(grid_columns, grid_rows).is_none());
}
