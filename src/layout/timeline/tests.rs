use super::*;
use jiff::{SignedDuration, ToSpan as _, civil::date};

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
    let rects = layout.all_day_range_rects(
        layout.days[last],
        layout.days[last] + SignedDuration::from_hours(3 * 24),
    );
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

#[test]
fn stacked_grid_areas_get_the_same_height_and_a_gap_row() {
    let inner = Rect::new(1, 3, 100, 33);
    assert_eq!(grid_areas(inner, 1), [inner]);
    // 33 rows: two grids of 16 rows and one gap row.
    assert_eq!(
        grid_areas(inner, 2),
        [Rect::new(1, 3, 100, 16), Rect::new(1, 20, 100, 16)]
    );
    // 34 rows: the spare row stays below the lower grid.
    assert_eq!(
        grid_areas(Rect::new(1, 3, 100, 34), 2),
        [Rect::new(1, 3, 100, 16), Rect::new(1, 20, 100, 16)]
    );
}

#[tokio::test]
async fn the_fortnight_stacks_the_week_of_the_active_date_above_the_next_week() {
    let mut app = crate::ui::test_support::dense_day_app(0, false).await;
    app.config.week_start = "monday".into();
    // Thursday, November 5, 2026 is in the week that starts on Monday, November 2.
    app.active_date = date(2026, 11, 5);
    app.zoom = Zoom::Fortnight;
    let grids = TimelineLayout::grids(&app, Rect::new(0, 3, 120, 33), &[]).unwrap();
    let monday = date(2026, 11, 2);
    let week = |start: Date| {
        (0..7)
            .map(|offset| start + SignedDuration::from_hours(24 * offset))
            .collect::<Vec<_>>()
    };
    assert_eq!(grids.len(), 2);
    assert_eq!(grids[0].days, week(monday));
    assert_eq!(grids[1].days, week(monday + 7.days()));
    assert_eq!(grids[0].inner, Rect::new(1, 3, 118, 16));
    assert_eq!(grids[1].inner, Rect::new(1, 20, 118, 16));
    assert_eq!(grids[0].day_header(0).y, 3);
    assert_eq!(grids[1].day_header(0).y, 20);
    // The day columns of both grids line up.
    for (upper, lower) in grids[0].day_columns().iter().zip(grids[1].day_columns()) {
        assert_eq!((upper.x, upper.width), (lower.x, lower.width));
    }
    // `new` gives the upper grid.
    let first = TimelineLayout::new(&app, Rect::new(0, 3, 120, 33), &[]).unwrap();
    assert_eq!(first.days, grids[0].days);
    // A day level keeps one grid over the whole inner area.
    app.zoom = Zoom::Days(7);
    let grids = TimelineLayout::grids(&app, Rect::new(0, 3, 120, 33), &[]).unwrap();
    assert_eq!(grids.len(), 1);
    assert_eq!(grids[0].inner.height, 33);
}

#[tokio::test]
async fn the_fortnight_grids_share_the_all_day_lanes_and_the_viewport() {
    let mut app = crate::ui::test_support::dense_day_app(1, true).await;
    app.zoom = Zoom::Fortnight;
    app.timeline_start_minute = 9 * 60;
    let events = app.visible_events();
    let grids = TimelineLayout::grids(&app, Rect::new(0, 3, 120, 33), &events).unwrap();
    let active = grids
        .iter()
        .position(|grid| grid.days.contains(&app.active_date))
        .unwrap();
    let other = 1 - active;
    // Only the grid of the active date holds the all-day event, but both grids get its lane.
    assert!((0..7).any(|day| grids[active].all_day_event(day, 0).is_some()));
    assert!((0..7).all(|day| grids[other].all_day_event(day, 0).is_none()));
    assert_eq!(grids[0].all_day_lanes, 1);
    assert_eq!(grids[1].all_day_lanes, 1);
    assert_eq!(grids[0].viewport, grids[1].viewport);
    assert_eq!(grids[0].viewport.start_minute, 9 * 60);
    assert_eq!(
        grids[0].grid_y - grids[0].inner.y,
        grids[1].grid_y - grids[1].inner.y
    );
    // The grid rows of one range differ only by the offset of the lower grid.
    let day = grids[1].days[2];
    let at = |time| crate::ui::test_support::fixture_local_time(day, time);
    let rects = grids[1].range_rects(at("10:00"), at("11:00"));
    assert_eq!(rects.len(), 1);
    assert_eq!(
        rects[0].y,
        grids[1].grid_y + (60 / grids[1].viewport.minutes_per_row)
    );
    assert!(grids[0].range_rects(at("10:00"), at("11:00")).is_empty());
}

#[tokio::test]
async fn the_fortnight_fit_numbers_give_two_grids_with_six_timed_rows() {
    let mut app = crate::ui::test_support::dense_day_app(0, false).await;
    app.zoom = Zoom::Fortnight;
    let (columns, rows) = Zoom::Fortnight.minimum_size();
    // The content block adds one padding column on each side.
    let grids_at = |width: u16, height: u16| {
        TimelineLayout::grids(&app, Rect::new(0, 0, width + 2, height), &[]).unwrap()
    };
    let grids = grids_at(columns, rows);
    assert!(grids.iter().all(TimelineLayout::fits_width));
    assert!(grids.iter().all(|grid| grid.viewport.rows == 6));
    assert!(!grids_at(columns - 1, rows)[0].fits_width());
    assert!(grids_at(columns, rows - 1)[0].viewport.rows < 6);
}

#[tokio::test]
async fn a_grid_that_does_not_fit_paints_no_runs() {
    let mut app = crate::ui::test_support::dense_day_app(3, false).await;
    app.zoom = Zoom::Fortnight;
    let (columns, rows) = Zoom::Fortnight.minimum_size();
    let events = app.visible_events();
    let area = |width: u16| Rect::new(0, 0, width + 2, rows);
    let narrow = TimelineLayout::grids(&app, area(columns - 1), &events).unwrap();
    assert!(narrow.iter().all(|grid| !grid.fits_width()));
    let fitting = TimelineLayout::grids(&app, area(columns), &events).unwrap();
    let run_count = |grids: &[TimelineLayout]| {
        grids
            .iter()
            .map(|grid| grid.day_runs.iter().flatten().count())
            .sum::<usize>()
    };
    assert_eq!(run_count(&narrow), 0);
    assert!(narrow.iter().all(|grid| grid.day_runs.is_empty()));
    assert!(run_count(&fitting) > 0);
}

#[tokio::test]
async fn the_levels_without_a_time_grid_give_no_layout() {
    let mut app = crate::ui::test_support::dense_day_app(0, false).await;
    for zoom in [Zoom::Agenda, Zoom::Month, Zoom::Year, Zoom::Years] {
        app.zoom = zoom;
        assert!(
            TimelineLayout::new(&app, Rect::new(0, 3, 120, 33), &[]).is_none(),
            "{zoom:?}"
        );
    }
    app.zoom = Zoom::Fortnight;
    assert!(TimelineLayout::new(&app, Rect::new(0, 3, 120, 33), &[]).is_some());
}

#[tokio::test]
async fn a_grid_below_five_inner_rows_gives_no_layout() {
    let mut app = crate::ui::test_support::dense_day_app(0, false).await;
    app.zoom = Zoom::Days(1);
    assert!(TimelineLayout::new(&app, Rect::new(0, 0, 120, 4), &[]).is_none());
    assert!(TimelineLayout::new(&app, Rect::new(0, 0, 120, 5), &[]).is_some());
}

#[tokio::test]
async fn a_grid_of_five_rows_shows_two_all_day_events_only_as_an_overflow_row() {
    let mut app = crate::ui::test_support::dense_day_app(2, true).await;
    app.zoom = Zoom::Days(1);
    let events = app.visible_events();
    let layout = TimelineLayout::new(&app, Rect::new(0, 0, 120, 5), &events).unwrap();
    assert_eq!(layout.all_day_lanes, 0);
    assert_eq!(layout.all_day_overflow, 2);
    // The overflow row and the separator.
    assert_eq!(layout.all_day_rows, 2);
    assert_eq!(layout.grid_y, 3);
    // One row more shows both lanes without an overflow row.
    let layout = TimelineLayout::new(&app, Rect::new(0, 0, 120, 6), &events).unwrap();
    assert_eq!(layout.all_day_lanes, 2);
    assert_eq!(layout.all_day_overflow, 0);
    assert_eq!(layout.all_day_rows, 3);
}
