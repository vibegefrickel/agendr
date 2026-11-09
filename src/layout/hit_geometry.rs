//! The mouse targets of the calendar grid, built from the same layouts that the renderer draws.

use super::{
    FrameLayout, TimelineLayout,
    month::{day_grid_layout, month_row_budget},
    timeline::{raise_selected, timed_items, timeline_runs, timeline_segments},
    year::year_hit_geometry,
    years::years_hit_geometry,
};
use crate::{
    app::{App, FrameView, Zoom},
    hit_test::{
        CalendarDayColumn, CalendarEventRegion, CalendarHitGeometry, CalendarMonthCell,
        MonthHitGeometry, ScreenRect, TimelineHitGeometry,
    },
    model::Event,
};
use ratatui::layout::Rect;

/// Builds the hit geometry from the state alone. It computes its own `FrameView`, so the event
/// loop uses `calendar_hit_geometry_of` with the view of the viewport sync instead.
pub fn calendar_hit_geometry(app: &App, frame_area: Rect) -> Option<CalendarHitGeometry> {
    calendar_hit_geometry_of(app, &FrameView::new(app, frame_area))
}

/// Builds the hit geometry from the same `FrameView` that the renderer draws. It changes no
/// state.
pub fn calendar_hit_geometry_of(app: &App, view: &FrameView) -> Option<CalendarHitGeometry> {
    if app.popup_is_open() {
        return None;
    }
    let content = FrameLayout::new(view.area(), app.sidebar_visible).content;
    match app.zoom {
        Zoom::Days(columns) => {
            let events = view.events(app);
            let layout = view.timeline()?.first()?;
            if !layout.fits_width() {
                return None;
            }
            let geometry = timeline_hit_geometry(layout, &events, app.selected_event);
            Some(if columns == 1 {
                CalendarHitGeometry::Day(geometry)
            } else {
                CalendarHitGeometry::Week(geometry)
            })
        }
        Zoom::Fortnight => {
            let events = view.events(app);
            let layouts = view.timeline()?;
            if !layouts.iter().all(TimelineLayout::fits_width) {
                return None;
            }
            Some(CalendarHitGeometry::Fortnight(
                layouts
                    .iter()
                    .map(|layout| timeline_hit_geometry(layout, &events, app.selected_event))
                    .collect(),
            ))
        }
        Zoom::Month => month_hit_geometry(app, content),
        Zoom::Year => year_hit_geometry(app, content),
        Zoom::Years => years_hit_geometry(app, content),
        Zoom::Agenda => None,
    }
}

/// Converts a Ratatui rectangle into the provider-neutral rectangle of the hit testing.
pub(super) fn screen_rect(rect: Rect) -> ScreenRect {
    ScreenRect::new(rect.x, rect.y, rect.width, rect.height)
}

/// Gives the event regions in paint order: the all-day lanes, then the timed segments by day.
fn timeline_hit_geometry(
    layout: &TimelineLayout,
    events: &[&Event],
    selected: usize,
) -> TimelineHitGeometry {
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
    for (day_index, day) in layout.days.iter().enumerate() {
        let items = timed_items(layout.zone, events, *day);
        let cell = layout.day_cell(day_index);
        let segments = timeline_segments(events, &items, cell, layout.viewport);
        // A run is the painted box of an event. Only the selected run covers other runs, and it
        // comes last, so that the hit test finds it first.
        for run in raise_selected(timeline_runs(&segments), selected, cell) {
            event_regions.push(CalendarEventRegion {
                event_id: events[run.event_index].id.clone(),
                rect: screen_rect(run.rect),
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
    let layout = day_grid_layout(app, area)?;
    let mut cells = Vec::new();
    let mut event_regions = Vec::new();
    let cell_events = layout.cell_events(app);
    // A day of another month is empty and has no target.
    for (cell, events) in layout
        .cells
        .iter()
        .zip(cell_events)
        .filter(|(cell, _)| cell.in_month)
    {
        cells.push(CalendarMonthCell {
            date: cell.date,
            rect: screen_rect(cell.rect),
        });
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
