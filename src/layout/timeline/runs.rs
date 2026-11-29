//! The painted boxes of the timed events: one run for each stretch of rows with one rect.

use super::{
    TimelineLayout,
    segments::{BACKGROUND_EVENT_MINUTES, TimelineSegment, timeline_segments},
    timed_items,
};
use crate::layout::{TimelineItem, TimelineViewport};
use crate::model::Event;
use ratatui::layout::Rect;
use std::collections::BTreeMap;

/// Joins consecutive segments of one event for painting and for the hit test. A run ends where
/// the width of the event changes, so that no run covers the rows of another event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TimelineRun {
    pub(crate) event_index: usize,
    pub(crate) rect: Rect,
    /// A long event paints under the short events.
    pub(crate) is_long: bool,
    /// The sides where the viewport cuts the event.
    pub(crate) clipped: RunClip,
    /// The first run of the event in its day cell. Only this run shows the title.
    pub(crate) labeled: bool,
}

/// The sides where the viewport cuts an event. The painter shows a cue for each.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct RunClip {
    /// The event starts above the viewport.
    pub(crate) top: bool,
    /// The event ends below the viewport.
    pub(crate) bottom: bool,
}

/// Joins the segments into runs. The long runs come first, because they paint under the rest.
pub(crate) fn timeline_runs(segments: &[TimelineSegment]) -> Vec<TimelineRun> {
    let mut by_event = BTreeMap::<usize, Vec<TimelineSegment>>::new();
    for segment in segments {
        debug_assert!(segment.end_minute > segment.start_minute);
        by_event
            .entry(segment.event_index)
            .or_default()
            .push(*segment);
    }
    let mut runs = Vec::new();
    for (event_index, mut event_segments) in by_event {
        event_segments.sort_by_key(|segment| (segment.rect.y, segment.rect.x));
        let mut current = None::<TimelineRun>;
        for segment in event_segments {
            if let Some(run) = current.as_mut()
                && run.rect.y.saturating_add(run.rect.height) == segment.rect.y
                && run.rect.x == segment.rect.x
                && run.rect.width == segment.rect.width
            {
                run.rect.height = run.rect.height.saturating_add(segment.rect.height);
                run.clipped.bottom = segment.continues_below;
            } else {
                if let Some(run) = current.take() {
                    runs.push(run);
                }
                current = Some(TimelineRun {
                    event_index,
                    rect: segment.rect,
                    is_long: segment.is_long,
                    clipped: RunClip {
                        top: segment.continues_from_above,
                        bottom: segment.continues_below,
                    },
                    labeled: !runs
                        .iter()
                        .any(|earlier: &TimelineRun| earlier.event_index == event_index),
                });
            }
        }
        if let Some(run) = current {
            runs.push(run);
        }
    }
    runs.sort_by_key(|run| (!run.is_long, run.rect.y, run.rect.x, run.event_index));
    runs
}

/// Puts the selected event on top of its day cell: one run over the full width of the cell
/// replaces its runs, and that run comes last. It covers the events that overlap it, and the hit
/// test finds it first. The drawing and the hit test take the runs from here. A cell with more
/// overlaps than columns gives an event no segment in some rows, so the rows come from the item
/// and the viewport, not from the runs.
pub(crate) fn raise_selected(
    runs: Vec<TimelineRun>,
    selected: Option<&TimelineItem>,
    cell: Rect,
    viewport: TimelineViewport,
) -> Vec<TimelineRun> {
    let Some(item) = selected else {
        return runs;
    };
    let mut runs = runs
        .into_iter()
        .filter(|run| run.event_index != item.event_index)
        .collect::<Vec<_>>();
    if let Some((row, rows)) = viewport.rows_for_range(item.start_minute, item.end_minute) {
        runs.push(TimelineRun {
            event_index: item.event_index,
            rect: Rect::new(cell.x, cell.y.saturating_add(row), cell.width, rows),
            is_long: item.end_minute.saturating_sub(item.start_minute) >= BACKGROUND_EVENT_MINUTES,
            clipped: RunClip {
                top: item.start_minute < viewport.start_minute,
                bottom: item.end_minute > viewport.end_minute(),
            },
            labeled: true,
        });
    }
    runs
}

impl TimelineLayout {
    /// Paints the runs of each day once, so that the draw and the hit geometry of one frame read
    /// the same runs.
    pub(super) fn with_runs(mut self, events: &[&Event], selected: usize) -> Self {
        let day_items = self
            .days
            .iter()
            .map(|day| timed_items(&self.zone, events, *day))
            .collect::<Vec<_>>();
        // The flag reads the items, not the runs, so that a scroll does not change it.
        self.shows_timed_selection = day_items
            .iter()
            .flatten()
            .any(|item| item.event_index == selected);
        self.day_runs = day_items
            .iter()
            .enumerate()
            .map(|(day_index, items)| {
                #[cfg(test)]
                crate::app::count_work(crate::app::FrameWork::TimelineRuns);
                let cell = self.day_cell(day_index);
                let segments = timeline_segments(events, items, cell, self.viewport);
                let item = items.iter().find(|item| item.event_index == selected);
                raise_selected(timeline_runs(&segments), item, cell, self.viewport)
            })
            .collect();
        self
    }

    /// Gives the painted runs of each day, from left to right. In a day, the selected run comes
    /// last, so that it covers the other runs and the hit test finds it first.
    pub(crate) fn day_runs(&self) -> &[Vec<TimelineRun>] {
        &self.day_runs
    }

    /// Tells whether a timed event of this grid is the selected event. Then only the selected
    /// box shows the times and the details.
    pub(crate) const fn shows_timed_selection(&self) -> bool {
        self.shows_timed_selection
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One grid row per hour, from midnight on, for 20 rows.
    const VIEWPORT: TimelineViewport = TimelineViewport {
        start_minute: 0,
        minutes_per_row: 60,
        rows: 20,
    };

    /// Gives a run of event 0 with a rect and the clip sides.
    fn run(rect: Rect, top: bool, bottom: bool) -> TimelineRun {
        TimelineRun {
            event_index: 0,
            rect,
            is_long: false,
            clipped: RunClip { top, bottom },
            labeled: false,
        }
    }

    #[test]
    fn raise_selected_joins_the_runs_into_one_full_width_run() {
        // The grid shows 02:00 to 12:00 in ten rows. The event runs from 01:00 to 13:00.
        let viewport = TimelineViewport {
            start_minute: 120,
            minutes_per_row: 60,
            rows: 10,
        };
        let cell = Rect::new(10, 2, 30, 10);
        let first = run(Rect::new(10, 2, 10, 6), true, false);
        let last = run(Rect::new(10, 8, 30, 4), false, true);
        let other = TimelineRun {
            event_index: 1,
            ..run(Rect::new(20, 2, 20, 6), false, false)
        };
        let item = TimelineItem {
            event_index: 0,
            start_minute: 60,
            end_minute: 780,
        };
        let runs = raise_selected(vec![first, other, last], Some(&item), cell, viewport);
        assert_eq!(runs.len(), 2);
        assert_eq!(runs[0].event_index, 1);
        let raised = runs[1];
        assert_eq!(raised.event_index, 0);
        assert_eq!(raised.rect, Rect::new(10, 2, 30, 10));
        assert!(raised.is_long);
        assert_eq!(
            raised.clipped,
            RunClip {
                top: true,
                bottom: true
            }
        );
        assert!(raised.labeled);
    }

    #[test]
    fn raise_selected_takes_the_rows_from_the_item_when_runs_are_missing() {
        let cell = Rect::new(10, 3, 6, 20);
        let other = TimelineRun {
            event_index: 1,
            ..run(Rect::new(10, 13, 6, 1), false, false)
        };
        let item = TimelineItem {
            event_index: 0,
            start_minute: 10 * 60,
            end_minute: 22 * 60,
        };
        let runs = raise_selected(vec![other], Some(&item), cell, VIEWPORT);
        assert_eq!(runs.len(), 2);
        let raised = runs[1];
        // A run that covers only the later rows gives the same box over all rows of the item.
        let partial = run(Rect::new(10, 15, 6, 8), false, true);
        assert_eq!(
            raise_selected(vec![other, partial], Some(&item), cell, VIEWPORT),
            runs
        );
        assert_eq!(raised.event_index, 0);
        assert_eq!(raised.rect, Rect::new(10, 13, 6, 10));
        assert!(raised.is_long);
        assert_eq!(
            raised.clipped,
            RunClip {
                top: false,
                bottom: true
            }
        );
        assert!(raised.labeled);
        // Without a selected item on the day, the runs stay as they are.
        assert_eq!(
            raise_selected(vec![other], None, cell, VIEWPORT),
            vec![other]
        );
    }
}
