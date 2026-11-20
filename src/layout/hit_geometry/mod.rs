//! The mouse targets of the calendar grid and the Calendar Manager, built from the same layouts
//! that the renderer draws.

use super::{
    CalendarManagerLayout, TimelineLayout,
    month::{MonthGrid, month_row_budget},
    year::year_hit_geometry,
    years::years_hit_geometry,
};
use crate::{
    app::{App, FrameView, Mode, Zoom},
    hit_test::{
        CalendarDayColumn, CalendarEventRegion, CalendarHitGeometry, CalendarManagerHitGeometry,
        CalendarMonthCell, CalendarRowRegion, MonthHitGeometry, ScreenRect, TimelineHitGeometry,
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
/// state. A popup above the Calendar Manager leaves it without targets.
pub fn calendar_hit_geometry_of(app: &App, view: &FrameView) -> Option<CalendarHitGeometry> {
    if matches!(app.mode(), Mode::CalendarManager | Mode::CalendarDetails) {
        return view.calendar_manager().map(calendar_manager_hit_geometry);
    }
    if app.popup_is_open() {
        return None;
    }
    match app.zoom {
        Zoom::Days(columns) => {
            let events = view.events(app);
            let layout = view.timeline()?.first()?;
            if !layout.fits_width() {
                return None;
            }
            let geometry = timeline_hit_geometry(layout, &events);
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
                    .map(|layout| timeline_hit_geometry(layout, &events))
                    .collect(),
            ))
        }
        Zoom::Month => Some(month_hit_geometry(app, view.month()?)),
        Zoom::Year => Some(year_hit_geometry(view.year()?)),
        Zoom::Years => Some(years_hit_geometry(app, view.years()?)),
        Zoom::Agenda => None,
    }
}

/// Converts a Ratatui rectangle into the provider-neutral rectangle of the hit testing.
pub(super) const fn screen_rect(rect: Rect) -> ScreenRect {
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
    // A run is the painted box of an event. Only the selected run covers other runs, and it
    // comes last, so that the hit test finds it first.
    for run in layout.day_runs().iter().flatten() {
        event_regions.push(CalendarEventRegion {
            event_id: events[run.event_index].id.clone(),
            rect: screen_rect(run.rect),
        });
    }
    TimelineHitGeometry {
        day_columns,
        all_day_area,
        timed_area,
        viewport: layout.viewport,
        event_regions,
    }
}

/// Gives each visible calendar row and the details pane a target.
fn calendar_manager_hit_geometry(layout: &CalendarManagerLayout) -> CalendarHitGeometry {
    CalendarHitGeometry::CalendarManager(CalendarManagerHitGeometry {
        rows: layout
            .calendar_rows()
            .map(|(index, rect)| CalendarRowRegion {
                index,
                rect: screen_rect(rect),
            })
            .collect(),
        details: screen_rect(layout.details_box),
    })
}

/// Gives each month cell and each shown event row a target. A hidden event gets none.
fn month_hit_geometry(app: &App, grid: &MonthGrid) -> CalendarHitGeometry {
    let mut cells = Vec::new();
    let mut event_regions = Vec::new();
    // A day of another month is empty and has no target.
    for (cell, events) in grid.cells(app).filter(|(cell, _)| cell.in_month) {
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
    CalendarHitGeometry::Month(MonthHitGeometry {
        cells,
        event_regions,
    })
}

#[cfg(test)]
mod tests;
