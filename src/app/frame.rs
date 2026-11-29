//! The values that one frame computes once: the visible events, the time grids, the Month day
//! grid, the Year and Years layouts, the Calendar Manager panes and the drag preview. The
//! viewport sync, the draw and the hit geometry of one frame read the same values.

use crate::{
    app::{App, DragPreview, DragState, Zoom},
    layout::{
        CalendarManagerLayout, FrameLayout, MonthGrid, TimelineLayout, YearLayout, YearsLayout,
        year_layout, years_layout,
    },
    model::Event,
};
use ratatui::layout::Rect;

/// The shared values of one frame.
///
/// The event loop keeps it only from the viewport sync to the hit geometry of the same frame,
/// and the app does not change between these steps. Only the viewport sync makes a view, and a
/// view has no `Clone`, so that no caller keeps it longer.
#[derive(Debug)]
pub struct FrameView {
    /// The frame area that the layouts use.
    area: Rect,
    /// The `visible_events()` order as indices into the snapshot events. If no reader of this
    /// frame needs the list, it is `None`: the Year, the Years and the Calendar Manager, all
    /// without a drag preview.
    visible: Option<Vec<usize>>,
    /// The time grids of a day level or the Fortnight. Other levels and the Calendar Manager
    /// have none.
    timeline: Option<Vec<TimelineLayout>>,
    /// The day grid of the Month level with the events of each cell. Other levels and the
    /// Calendar Manager have none.
    month: Option<MonthGrid>,
    /// The month blocks of the Year level. Other levels, the Calendar Manager and an area that is
    /// too small have none.
    year: Option<YearLayout>,
    /// The year cells of the Years level. Other levels, the Calendar Manager and an area that is
    /// too small have none.
    years: Option<YearsLayout>,
    /// The two panes and the list rows of the Calendar Manager. The calendar views have none.
    calendar_manager: Option<CalendarManagerLayout>,
    /// The proposed target of an active drag.
    drag_preview: Option<DragPreview>,
}

impl FrameView {
    /// Computes the values of one frame from the current state.
    pub(crate) fn new(app: &App, area: Rect) -> Self {
        Self::with_visible(app, area, None)
    }

    /// Computes the time grids, the day grid, the Year and Years layouts, the Calendar Manager
    /// panes and the drag preview. If the viewport sync already has the visible list, it gives
    /// that list, so that one frame filters the events only once. Without a list, the view
    /// filters the events only for a time grid or a drag preview.
    pub(crate) fn with_visible(app: &App, area: Rect, visible: Option<Vec<usize>>) -> Self {
        let in_manager = app.in_calendar_manager();
        let has_time_grid = app.zoom.has_time_grid() && !in_manager;
        let lists_events = matches!(app.zoom, Zoom::Agenda | Zoom::Month) && !in_manager;
        let visible = visible.or_else(|| {
            (has_time_grid || lists_events || app.drag_session.state == DragState::Preview)
                .then(|| app.visible_event_indices())
        });
        let events = visible
            .as_deref()
            .map_or_default(|indices| app.events_at(indices));
        let content = FrameLayout::new(area).body;
        let timeline = has_time_grid
            .then(|| TimelineLayout::grids(app, content, &events))
            .flatten();
        let month = (app.zoom == Zoom::Month && !in_manager)
            .then(|| MonthGrid::new(app, content, visible.as_deref().unwrap_or_default()))
            .flatten();
        let year = (app.zoom == Zoom::Year && !in_manager)
            .then(|| year_layout(app, content))
            .flatten();
        let years = (app.zoom == Zoom::Years && !in_manager)
            .then(|| years_layout(content))
            .flatten();
        let calendar_manager = in_manager.then(|| {
            CalendarManagerLayout::new(content, &app.snapshot.calendars, app.selected_calendar)
        });
        let drag_preview = app.drag_preview_among(&events);
        Self {
            area,
            visible,
            timeline,
            month,
            year,
            years,
            calendar_manager,
            drag_preview,
        }
    }

    /// Gives the frame area.
    pub(crate) const fn area(&self) -> Rect {
        self.area
    }

    /// Gives the visible events in `visible_events()` order. `selected_event` indexes this list.
    /// A view without a list filters the events again, so that a new reader still gets the
    /// right list.
    pub(crate) fn events<'app>(&self, app: &'app App) -> Vec<&'app Event> {
        self.visible
            .as_deref()
            .map_or_else(|| app.visible_events(), |indices| app.events_at(indices))
    }

    /// Gives the time grids from top to bottom. A level without a usable grid gives none.
    pub(crate) fn timeline(&self) -> Option<&[TimelineLayout]> {
        self.timeline.as_deref()
    }

    /// Gives the day grid of the Month level. A level without a usable grid gives none.
    pub(crate) const fn month(&self) -> Option<&MonthGrid> {
        self.month.as_ref()
    }

    /// Gives the month blocks of the Year level. A level without a usable layout gives none.
    pub(crate) const fn year(&self) -> Option<&YearLayout> {
        self.year.as_ref()
    }

    /// Gives the year cells of the Years level. A level without a usable layout gives none.
    pub(crate) const fn years(&self) -> Option<&YearsLayout> {
        self.years.as_ref()
    }

    /// Gives the panes of the Calendar Manager. The calendar views give none.
    pub(crate) const fn calendar_manager(&self) -> Option<&CalendarManagerLayout> {
        self.calendar_manager.as_ref()
    }

    /// Gives the proposed target of an active drag.
    pub(crate) const fn drag_preview(&self) -> Option<&DragPreview> {
        self.drag_preview.as_ref()
    }
}

/// A computation that one frame must do only once.
#[cfg(test)]
#[derive(Debug, Clone, Copy)]
pub(crate) enum FrameWork {
    VisibleEvents,
    TimelineLayout,
    DragPreview,
    /// The bucket pass of the Month cells.
    MonthBuckets,
    /// The painted runs of one day of a time grid.
    TimelineRuns,
    /// The month blocks of the Year level.
    YearLayout,
    /// The year cells of the Years level.
    YearsLayout,
    /// One row of the search result list.
    SearchRows,
    /// One event that the bucket pass of the Month cells examines.
    MonthBucketEvents,
}

#[cfg(test)]
thread_local! {
    static FRAME_WORK: std::cell::Cell<[usize; 9]> = const { std::cell::Cell::new([0; 9]) };
}

/// Counts one run of a frame computation on this test thread.
#[cfg(test)]
pub(crate) fn count_work(work: FrameWork) {
    FRAME_WORK.with(|counts| {
        let mut values = counts.get();
        values[work as usize] += 1;
        counts.set(values);
    });
}

/// Gives the runs of a frame computation on this test thread and sets the count back to zero.
#[cfg(test)]
pub(crate) fn take_work_count(work: FrameWork) -> usize {
    FRAME_WORK.with(|counts| {
        let mut values = counts.get();
        let count = values[work as usize];
        values[work as usize] = 0;
        counts.set(values);
        count
    })
}
