use super::*;
use crate::app::Modal;
use crate::hit_test::CalendarHitTarget;
use crate::ui::test_support::{dense_day_app, fixture_local_time};
use chrono::{Duration, NaiveDate};

#[tokio::test]
async fn a_grid_that_shows_the_too_small_message_has_no_mouse_targets() {
    let mut app = dense_day_app(3, false).await;
    // The body has 7 rows, so that the month grid is too small.
    let small = Rect::new(0, 0, 40, 9);
    app.zoom = Zoom::Days(7);
    assert!(calendar_hit_geometry(&app, small).is_none());
    app.zoom = Zoom::Month;
    assert!(calendar_hit_geometry(&app, small).is_none());
    app.zoom = Zoom::Days(1);
    assert!(calendar_hit_geometry(&app, small).is_some());
}

#[tokio::test]
async fn an_open_popup_leaves_the_grid_without_mouse_targets() {
    let mut app = dense_day_app(3, false).await;
    let area = Rect::new(0, 0, 160, 60);
    app.zoom = Zoom::Days(1);
    assert!(calendar_hit_geometry(&app, area).is_some());
    for modal in [Modal::Help { scroll: 0 }, Modal::DiscardConfirm] {
        app.enter_modal(modal);
        assert!(calendar_hit_geometry(&app, area).is_none());
        app.close_all_modals();
    }
}

#[tokio::test]
async fn all_day_events_stay_out_of_timed_overlap_geometry() {
    let mut app = dense_day_app(3, false).await;
    let mut all_day = app.snapshot.events[0].clone();
    all_day.id = "all-day-vacation".into();
    all_day.title = "Vacation".into();
    all_day.all_day = true;
    all_day.all_day_start_date = Some(app.active_date);
    all_day.all_day_end_date_exclusive = Some(app.active_date + Duration::days(1));
    app.snapshot.events.push(all_day);
    app.zoom = Zoom::Days(1);
    crate::ui::test_support::pin_half_hour_rows(&mut app);

    let Some(CalendarHitGeometry::Day(geometry)) =
        calendar_hit_geometry(&app, Rect::new(0, 0, 160, 60))
    else {
        panic!("day geometry must be available");
    };
    let all_day_region = geometry
        .event_regions
        .iter()
        .find(|region| region.event_id == "all-day-vacation")
        .expect("all-day event must have a lane region");
    assert!(all_day_region.rect.y < geometry.timed_area.y);

    let timed_regions = geometry
        .event_regions
        .iter()
        .filter(|region| region.event_id.starts_with("dense-"))
        .collect::<Vec<_>>();
    assert_eq!(timed_regions.len(), 3);
    assert!(
        timed_regions
            .iter()
            .all(|region| { region.rect.y >= geometry.timed_area.y && region.rect.width > 0 })
    );
    assert!(
        timed_regions
            .iter()
            .all(|region| !all_day_region.rect.contains(region.rect.x, region.rect.y))
    );
}

#[tokio::test]
async fn day_timeline_assigns_geometry_to_every_event_in_a_dense_schedule() {
    let mut app = dense_day_app(10, false).await;
    let day = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
    // The schedule holds local wall-clock times from 08:00 to 18:00. The fixture derives the
    // provider instants through the local zone of the renderer, so a machine in the UTC zone
    // sees the same local schedule. At most two events overlap, so every event fits in the day
    // timeline without clipping.
    let schedule = [
        ("08:00", "09:00"),
        ("08:30", "10:00"),
        ("09:00", "11:00"),
        ("10:00", "12:00"),
        ("11:00", "13:00"),
        ("12:30", "14:00"),
        ("13:00", "15:00"),
        ("15:00", "16:00"),
        ("16:00", "17:00"),
        ("17:00", "18:00"),
    ];
    for (event, (start, end)) in app.snapshot.events.iter_mut().zip(schedule) {
        event.start = fixture_local_time(day, start);
        event.end = fixture_local_time(day, end);
    }
    app.active_date = day;
    app.zoom = Zoom::Days(1);
    app.timeline_start_minute = 7 * 60;
    assert_eq!(app.visible_events().len(), 10);

    let Some(CalendarHitGeometry::Day(geometry)) =
        calendar_hit_geometry(&app, Rect::new(0, 0, 120, 48))
    else {
        panic!("day geometry must be available");
    };
    let timed_regions = geometry
        .event_regions
        .iter()
        .filter(|region| region.event_id.starts_with("dense-"))
        .collect::<Vec<_>>();
    assert_eq!(
        timed_regions
            .iter()
            .map(|region| region.event_id.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        10
    );
    assert!(timed_regions.iter().all(|region| {
        region.rect.width > 0
            && region.rect.height > 0
            && region.rect.x >= geometry.timed_area.x
            && region.rect.x.saturating_add(region.rect.width)
                <= geometry
                    .timed_area
                    .x
                    .saturating_add(geometry.timed_area.width)
            && region.rect.y >= geometry.timed_area.y
            && region.rect.y.saturating_add(region.rect.height)
                <= geometry
                    .timed_area
                    .y
                    .saturating_add(geometry.timed_area.height)
    }));
}

#[tokio::test]
async fn the_fortnight_gives_one_time_grid_geometry_for_each_week() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Fortnight;
    let Some(CalendarHitGeometry::Fortnight(grids)) =
        calendar_hit_geometry(&app, Rect::new(0, 0, 120, 40))
    else {
        panic!("the Fortnight gives two time grids");
    };
    let upper = &grids[0];
    let lower = &grids[1];
    assert_eq!(grids.len(), 2);
    assert_eq!(upper.viewport, lower.viewport);
    assert_eq!(
        lower.day_columns[0].date,
        upper.day_columns[0].date + Duration::days(7)
    );
    assert!(lower.timed_area.y > upper.timed_area.y + upper.timed_area.height);
    let column = lower.day_columns[2];
    let point = (column.rect.x + 1, lower.timed_area.y + 3);
    let minute = lower.viewport.start_minute + 3 * lower.viewport.minutes_per_row;
    let geometry = CalendarHitGeometry::Fortnight(grids.clone());
    assert_eq!(
        geometry.hit_test(point.0, point.1),
        CalendarHitTarget::TimedSlot {
            date: column.date,
            minute
        }
    );
    assert_eq!(geometry.day_cell_date(point.0, point.1), Some(column.date));
    let region = &upper.event_regions[0];
    assert_eq!(
        geometry.hit_test(region.rect.x, region.rect.y),
        CalendarHitTarget::ExistingEvent {
            event_id: region.event_id.clone()
        }
    );
    let gap = lower.day_columns[0].rect.y - 2;
    assert_eq!(
        geometry.hit_test(column.rect.x + 1, gap),
        CalendarHitTarget::OutsideCalendar
    );
}

#[tokio::test]
async fn a_fortnight_grid_that_is_too_narrow_has_no_mouse_targets() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Fortnight;
    // Seven day columns need 42 columns next to the 7 of the time labels.
    assert!(calendar_hit_geometry(&app, Rect::new(0, 0, 48, 40)).is_none());
    assert!(matches!(
        calendar_hit_geometry(&app, Rect::new(0, 0, 160, 40)),
        Some(CalendarHitGeometry::Fortnight(_))
    ));
}

/// Gives a press of the primary button at a point.
fn press_at((x, y): (u16, u16)) -> crate::input::PointerEvent {
    crate::input::PointerEvent {
        position: Some(crate::input::PointerPosition { x, y }),
        button: Some(crate::input::PointerButton::Primary),
        action: crate::input::PointerAction::Press,
    }
}

#[tokio::test]
async fn a_click_on_a_drawn_calendar_row_selects_it_and_a_second_click_toggles_it() {
    let mut app = dense_day_app(1, false).await;
    app.open_calendar_manager();
    let area = Rect::new(0, 0, 120, 40);
    let buffer = crate::ui::test_support::render_buffer(&mut app, area.width, area.height);
    let personal = crate::ui::test_support::find_in_buffer(&buffer, "Personal").unwrap();
    let index = app
        .snapshot
        .calendars
        .iter()
        .position(|calendar| calendar.title == "Personal")
        .unwrap();
    let geometry = calendar_hit_geometry(&app, area).unwrap();
    assert_eq!(
        geometry.hit_test(personal.0, personal.1),
        CalendarHitTarget::CalendarRow { index }
    );

    assert!(
        app.handle_pointer_with_hit_test(press_at(personal), Some(&geometry))
            .is_none()
    );
    assert_eq!(app.selected_calendar, index);
    let action = app.handle_pointer_with_hit_test(press_at(personal), Some(&geometry));
    assert_eq!(action, Some(crate::app::UserAction::ToggleSelectedCalendar));
    let command = app.execute_action(action.unwrap());
    let Some(crate::app::AppCommand::Worker(crate::app::WorkerCommand::SetCalendarEnabled(
        id,
        enabled,
    ))) = command
    else {
        panic!("{command:?}");
    };
    assert_eq!(
        (id.as_str(), enabled),
        (app.snapshot.calendars[index].id.as_str(), false)
    );

    // A click in the details pane moves the key focus there.
    let details = crate::ui::test_support::find_in_buffer(&buffer, "Backend capabilities").unwrap();
    assert_eq!(
        geometry.hit_test(details.0, details.1),
        CalendarHitTarget::CalendarDetails
    );
    assert!(
        app.handle_pointer_with_hit_test(press_at(details), Some(&geometry))
            .is_none()
    );
    assert_eq!(app.mode(), Mode::CalendarDetails);

    // A popup above the manager takes the mouse.
    app.enter_modal(Modal::Help { scroll: 0 });
    assert!(calendar_hit_geometry(&app, area).is_none());
}
