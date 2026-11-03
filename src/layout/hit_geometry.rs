//! The mouse targets of the calendar grid, built from the same layouts that the renderer draws.

use super::{
    FrameLayout, TimelineLayout,
    month::{month_grid_layout, month_row_budget},
    timeline::{long_event_paints, long_event_visual_runs, timed_items, timeline_segments},
};
use crate::{
    app::{App, View},
    hit_test::{
        CalendarDayColumn, CalendarEventRegion, CalendarHitGeometry, CalendarMonthCell,
        MonthHitGeometry, ScreenRect, TimelineHitGeometry,
    },
    model::Event,
};
use ratatui::layout::Rect;

/// Produces the same calendar-grid geometry used by the current renderer for
/// provider-neutral pointer hit testing. It has no UI or application effects.
pub fn calendar_hit_geometry(app: &App, frame_area: Rect) -> Option<CalendarHitGeometry> {
    if app.popup_is_open() {
        return None;
    }
    let content = FrameLayout::new(frame_area, app.sidebar_visible).content;
    match app.view {
        View::Day | View::Week => {
            let events = app.visible_events();
            let layout = TimelineLayout::new(app, content, &events)?;
            if !layout.fits_width() {
                return None;
            }
            let geometry = timeline_hit_geometry(&layout, &events);
            Some(if app.view == View::Day {
                CalendarHitGeometry::Day(geometry)
            } else {
                CalendarHitGeometry::Week(geometry)
            })
        }
        View::Month => month_hit_geometry(app, content),
        View::Agenda => None,
    }
}

/// Converts a Ratatui rectangle into the provider-neutral rectangle of the hit testing.
fn screen_rect(rect: Rect) -> ScreenRect {
    ScreenRect::new(rect.x, rect.y, rect.width, rect.height)
}

/// Gives the event regions in paint order: the all-day lanes, then the timed segments by day.
fn timeline_hit_geometry(layout: &TimelineLayout, events: &[&Event]) -> TimelineHitGeometry {
    let inner = layout.inner;
    let day_columns = layout
        .days
        .iter()
        .zip(layout.day_columns())
        .map(|(date, column)| CalendarDayColumn {
            date: *date,
            rect: screen_rect(Rect::new(
                column.x,
                layout.all_day_y(),
                column.width,
                inner.height.saturating_sub(1),
            )),
        })
        .collect::<Vec<_>>();
    let all_day_area = (layout.all_day_lanes > 0)
        .then(|| screen_rect(layout.day_span(layout.all_day_y(), layout.all_day_lanes)));
    let timed_area = screen_rect(layout.day_span(layout.grid_y, layout.viewport.rows));
    let mut event_regions = Vec::new();
    for lane in 0..layout.all_day_lanes {
        for day_index in 0..layout.days.len() {
            if let Some(event_index) = layout.all_day_event(day_index, lane) {
                event_regions.push(CalendarEventRegion {
                    event_id: events[event_index].id.clone(),
                    rect: screen_rect(layout.all_day_lane(day_index, lane)),
                });
            }
        }
    }
    let mut labeled_long_events = std::collections::HashSet::new();
    for (day_index, day) in layout.days.iter().enumerate() {
        let items = timed_items(layout.zone, events, *day);
        let cell = layout.day_cell(day_index);
        let segments = timeline_segments(events, &items, cell, layout.viewport);
        // A long event answers only where the renderer paints its rail and its label.
        let paints = long_event_paints(
            &long_event_visual_runs(&segments),
            layout.days.len() == 1,
            cell,
            &mut labeled_long_events,
        );
        for paint in paints {
            for rect in [paint.rail, paint.label].into_iter().flatten() {
                event_regions.push(CalendarEventRegion {
                    event_id: events[paint.run.event_index].id.clone(),
                    rect: screen_rect(rect),
                });
            }
        }
        for positioned in segments.into_iter().filter(|segment| !segment.is_long) {
            debug_assert!(positioned.end_minute > positioned.start_minute);
            event_regions.push(CalendarEventRegion {
                event_id: events[positioned.event_index].id.clone(),
                rect: screen_rect(positioned.rect),
            });
        }
    }
    TimelineHitGeometry {
        day_columns,
        all_day_area,
        timed_area,
        viewport: layout.viewport,
        event_regions,
    }
}

/// Gives each month cell and each shown event row a target; hidden events get none.
fn month_hit_geometry(app: &App, area: Rect) -> Option<CalendarHitGeometry> {
    let layout = month_grid_layout(app, area)?;
    let mut cells = Vec::new();
    let mut event_regions = Vec::new();
    for cell in &layout.cells {
        cells.push(CalendarMonthCell {
            date: cell.date,
            rect: screen_rect(cell.rect),
        });
        let events = app.month_cell_events(cell.date);
        let (shown_count, _) = month_row_budget(events.len(), cell.content.height);
        for (line, event) in events.into_iter().take(shown_count).enumerate() {
            event_regions.push(CalendarEventRegion {
                event_id: event.id.clone(),
                rect: screen_rect(cell.event_row(line)),
            });
        }
    }
    Some(CalendarHitGeometry::Month(MonthHitGeometry {
        cells,
        event_regions,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Modal;
    use crate::ui::test_support::{dense_day_app, fixture_local_time};
    use chrono::{Duration, NaiveDate};

    #[tokio::test]
    async fn a_grid_that_shows_the_too_small_message_has_no_mouse_targets() {
        let mut app = dense_day_app(3, false).await;
        // The body has 7 rows, so that the month grid is too small.
        let small = Rect::new(0, 0, 40, 9);
        app.view = View::Week;
        assert!(calendar_hit_geometry(&app, small).is_none());
        app.view = View::Month;
        assert!(calendar_hit_geometry(&app, small).is_none());
        app.view = View::Day;
        assert!(calendar_hit_geometry(&app, small).is_some());
    }

    #[tokio::test]
    async fn an_open_popup_leaves_the_grid_without_mouse_targets() {
        let mut app = dense_day_app(3, false).await;
        let area = Rect::new(0, 0, 160, 60);
        app.view = View::Day;
        app.enter_modal(Modal::Calendars);
        assert!(calendar_hit_geometry(&app, area).is_some());
        app.close_all_modals();
        for modal in [Modal::Help { scroll: 0 }, Modal::Details { scroll: 0 }] {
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
        app.view = View::Day;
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
        // These are explicit 08:00–18:00 local wall-clock times. The fixture
        // derives provider instants through the renderer's local zone, so UTC
        // CI sees the same local schedule. The maximum concurrency is
        // two, so every event must fit in the day timeline without clipping.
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
        app.view = View::Day;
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
}
