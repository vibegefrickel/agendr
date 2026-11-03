//! The painted runs of the long events: one rail and one label for each event.

use super::segments::TimelineSegment;
use ratatui::layout::Rect;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Joins consecutive long-event segments for painting. The segments stay the source of the hit
/// test. A run only decides how the painter draws a long event.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LongEventVisualRun {
    pub(crate) event_index: usize,
    pub(crate) rect: Rect,
    pub(crate) clipped_top: bool,
    pub(crate) clipped_bottom: bool,
}

/// Joins the long-event segments of one event into runs, so that the painter draws one rail.
pub(crate) fn long_event_visual_runs(segments: &[TimelineSegment]) -> Vec<LongEventVisualRun> {
    let mut by_event = BTreeMap::<usize, Vec<TimelineSegment>>::new();
    for segment in segments.iter().copied().filter(|segment| segment.is_long) {
        by_event
            .entry(segment.event_index)
            .or_default()
            .push(segment);
    }
    let mut runs = Vec::new();
    for (event_index, mut event_segments) in by_event {
        event_segments.sort_by_key(|segment| (segment.rect.y, segment.rect.x));
        let mut current = None::<LongEventVisualRun>;
        for segment in event_segments {
            if let Some(run) = current.as_mut()
                && run.rect.y.saturating_add(run.rect.height) == segment.rect.y
            {
                run.rect.height = run.rect.height.saturating_add(segment.rect.height);
                run.clipped_bottom = segment.continues_below;
            } else {
                if let Some(run) = current.take() {
                    runs.push(run);
                }
                current = Some(LongEventVisualRun {
                    event_index,
                    rect: segment.rect,
                    clipped_top: segment.continues_from_above,
                    clipped_bottom: segment.continues_below,
                });
            }
        }
        if let Some(run) = current {
            runs.push(run);
        }
    }
    runs.sort_by_key(|run| (run.rect.y, run.rect.x, run.event_index));
    runs
}

/// The rectangles in which one long-event run is painted. The renderer and the hit test read
/// the same value, so that a click selects only what the screen shows.
#[derive(Debug, Clone, Copy)]
pub(crate) struct LongEventPaint {
    pub(crate) run: LongEventVisualRun,
    /// The one-column rail of the Day view.
    pub(crate) rail: Option<Rect>,
    /// The one-row label. Only the first run of an event has one.
    pub(crate) label: Option<Rect>,
}

/// Places the rails and the labels of the long-event runs of one day cell.
///
/// The Day view gives each label its own row, so that two events with the same start do not
/// overwrite each other. `labeled` holds the events that already have a label on another day.
pub(crate) fn long_event_paints(
    runs: &[LongEventVisualRun],
    day_view: bool,
    cell: Rect,
    labeled: &mut HashSet<usize>,
) -> Vec<LongEventPaint> {
    let rail_indices = runs
        .iter()
        .map(|run| run.event_index)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .enumerate()
        .map(|(index, event_index)| (event_index, u16::try_from(index).unwrap_or(u16::MAX)))
        .collect::<BTreeMap<_, _>>();
    let rail_width = u16::try_from(rail_indices.len())
        .unwrap_or(u16::MAX)
        .min(cell.width);
    let label_x = cell.x.saturating_add(rail_width);
    let label_width = cell.x.saturating_add(cell.width).saturating_sub(label_x);
    let mut used_rows = HashSet::new();
    runs.iter()
        .map(|run| {
            let first_run = labeled.insert(run.event_index);
            if !day_view {
                // A Week label is one row. A rail in every grid row is noise.
                let label = first_run.then(|| Rect::new(run.rect.x, run.rect.y, run.rect.width, 1));
                return LongEventPaint {
                    run: *run,
                    rail: None,
                    label,
                };
            }
            // Day rails have a stable home next to the time axis.
            let rail_index = rail_indices[&run.event_index].min(cell.width.saturating_sub(1));
            let rail = Rect::new(
                cell.x.saturating_add(rail_index),
                run.rect.y,
                1,
                run.rect.height,
            );
            let label = first_run
                .then(|| {
                    (run.rect.y..run.rect.y.saturating_add(run.rect.height))
                        .find(|row| used_rows.insert(*row))
                })
                .flatten()
                .map(|row| Rect::new(label_x, row, label_width, 1));
            LongEventPaint {
                run: *run,
                rail: Some(rail),
                label,
            }
        })
        .collect()
}
