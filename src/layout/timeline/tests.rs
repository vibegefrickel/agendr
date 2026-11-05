use super::*;

#[tokio::test]
async fn a_timed_range_maps_to_the_grid_rows_of_its_day() {
    let mut app = crate::ui::test_support::dense_day_app(0, false).await;
    app.zoom = Zoom::Days(7);
    app.timeline_start_minute = 8 * 60;
    // 33 rows give a grid of 32 half-hour rows: 08:00 to midnight without spare rows.
    let layout = TimelineLayout::new(&app, Rect::new(0, 3, 120, 33), &[]).unwrap();
    let day = layout.days[1];
    let at = |time| crate::ui::test_support::fixture_local_time(day, time);
    let rects = layout.range_rects(at("15:00"), at("16:00"));
    let cell = layout.day_cell(1);
    assert_eq!(rects, [Rect::new(cell.x, cell.y + 14, cell.width, 2)]);
    assert!(layout.range_rects(at("01:00"), at("02:00")).is_empty());
}

#[tokio::test]
async fn an_all_day_range_maps_to_the_first_lane_of_its_shown_days() {
    let mut app = crate::ui::test_support::dense_day_app(1, true).await;
    app.zoom = Zoom::Days(7);
    let events = app.visible_events();
    let layout = TimelineLayout::new(&app, Rect::new(0, 3, 120, 33), &events).unwrap();
    let last = layout.days.len() - 1;
    // The range starts on the last shown day and runs past the view. Only that day shows it.
    let rects =
        layout.all_day_range_rects(layout.days[last], layout.days[last] + Duration::days(3));
    assert_eq!(rects, [layout.all_day_lane(last, 0)]);
    let rects = layout.all_day_range_rects(layout.days[1], layout.days[3]);
    assert_eq!(
        rects,
        [layout.all_day_lane(1, 0), layout.all_day_lane(2, 0)]
    );
    let empty = TimelineLayout::new(&app, Rect::new(0, 3, 120, 33), &[]).unwrap();
    assert!(
        empty
            .all_day_range_rects(layout.days[1], layout.days[3])
            .is_empty()
    );
}

#[test]
fn the_viewport_aligns_to_the_row_step_and_stops_at_midnight() {
    let viewport = timeline_viewport(8 * 60 + 15, 26, 13 * 60);
    assert_eq!(viewport.start_minute, 8 * 60);
    assert_eq!(viewport.minutes_per_row, 30);
    assert_eq!(viewport.rows, 26);
    assert_eq!(timeline_viewport(0, 10, 13 * 60).rows, 10);
}

#[test]
fn the_grid_starts_earlier_when_midnight_leaves_spare_rows() {
    // 08:00 to midnight is 32 half-hour rows. A 35-row grid starts at 06:30 instead.
    let viewport = timeline_viewport(8 * 60, 35, 13 * 60);
    assert_eq!(viewport.start_minute, 6 * 60 + 30);
    assert_eq!(viewport.rows, 35);
    // A scroll to the end stops where midnight is the last row.
    let end = timeline_viewport(22 * 60, 26, 13 * 60);
    assert_eq!(end.start_minute, 11 * 60);
    assert_eq!(end.rows, 26);
    // A grid taller than the day starts at midnight and shows the whole day.
    let tall = timeline_viewport(8 * 60, 200, 13 * 60);
    assert_eq!(tall.minutes_per_row, 10);
    assert_eq!(tall.start_minute, 0);
    assert_eq!(tall.rows, 144);
}

#[test]
fn the_row_step_zooms_in_until_the_window_fits_the_grid() {
    // 13 hours in 10 rows do not fit: the coarsest step stays, and the day scrolls.
    assert_eq!(timeline_viewport(0, 10, 13 * 60).minutes_per_row, 60);
    assert_eq!(timeline_viewport(0, 26, 13 * 60).minutes_per_row, 30);
    assert_eq!(timeline_viewport(0, 40, 13 * 60).minutes_per_row, 20);
    assert_eq!(timeline_viewport(0, 60, 13 * 60).minutes_per_row, 15);
    assert_eq!(timeline_viewport(0, 80, 13 * 60).minutes_per_row, 10);
    // The start snaps to the step of the zoom.
    assert_eq!(
        timeline_viewport(8 * 60 + 15, 40, 13 * 60).start_minute,
        8 * 60
    );
    assert_eq!(
        timeline_viewport(8 * 60 + 15, 80, 13 * 60).start_minute,
        8 * 60 + 10
    );
}

#[test]
fn all_day_lanes_keep_two_grid_rows_and_report_the_overflow() {
    assert_eq!(all_day_lane_layout(0, 20), (0, 0));
    assert_eq!(all_day_lane_layout(3, 20), (3, 0));
    assert_eq!(all_day_lane_layout(8, 10), (5, 3));
    assert_eq!(all_day_lane_layout(4, 5), (0, 4));
}
