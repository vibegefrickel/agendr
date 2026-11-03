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

/// Builds the hit geometry from the same layouts that the renderer draws. It changes no state.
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

/// Gives each month cell and each shown event row a target. A hidden event gets none.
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
mod tests;
