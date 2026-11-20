//! The painted rectangles of the timed events: one segment for each event in each grid row.

use crate::{layout::TimelineItem, layout::TimelineViewport, model::Event};
use ratatui::layout::Rect;

/// An event of this length or longer paints as a quiet background.
const BACKGROUND_EVENT_MINUTES: u16 = 6 * 60;

/// The z order of a long event. A short event paints above it.
const BACKGROUND_Z_ORDER: u8 = 0;

/// The z order of a short event.
const FOREGROUND_Z_ORDER: u8 = 1;

#[derive(Debug, Clone, Copy)]
pub(crate) struct TimelineSegment {
    pub(crate) event_index: usize,
    pub(crate) start_minute: u16,
    pub(crate) end_minute: u16,
    pub(crate) rect: Rect,
    pub(super) z_order: u8,
    pub(crate) is_long: bool,
    pub(super) continues_from_above: bool,
    pub(super) continues_below: bool,
}

/// The shared description of one grid row for the background and the foreground layer.
#[derive(Debug, Clone, Copy)]
struct SegmentRow {
    cell: Rect,
    row: u16,
    start_minute: u16,
    end_minute: u16,
    first_visible_row: bool,
    last_visible_row: bool,
}

/// The items that touch one grid row, split by length.
struct RowLayers {
    backgrounds: Vec<TimelineItem>,
    foreground: Vec<TimelineItem>,
}

impl RowLayers {
    const fn is_empty(&self) -> bool {
        self.backgrounds.is_empty() && self.foreground.is_empty()
    }

    /// Gives the width of the background layer. A short event takes the majority of the cell
    /// during an overlap. Without one, the long events share the whole width.
    fn background_width(&self, cell_width: u16) -> u16 {
        if self.foreground.is_empty() {
            cell_width
        } else if self.backgrounds.is_empty() {
            0
        } else {
            (cell_width / 3)
                .max(u16::try_from(self.backgrounds.len()).unwrap_or(u16::MAX))
                .min(cell_width.saturating_sub(1))
        }
    }
}

/// The only source of the timed-event geometry for painting and hit testing.
///
/// A logical event can yield several vertical segments. Each segment covers one grid row with
/// one set of active events. If an overlap ends, a long event takes back the width at once.
/// No two segments overlap inside one terminal row.
pub(crate) fn timeline_segments(
    events: &[&Event],
    items: &[TimelineItem],
    cell: Rect,
    viewport: TimelineViewport,
) -> Vec<TimelineSegment> {
    let mut segments = Vec::new();
    for row in 0..viewport.rows {
        let row_start = viewport
            .start_minute
            .saturating_add(row.saturating_mul(viewport.minutes_per_row));
        let row_end = row_start
            .saturating_add(viewport.minutes_per_row)
            .min(viewport.end_minute());
        let layers = classify_row(events, items, row_start, row_end);
        if layers.is_empty() {
            continue;
        }
        // The split is local to the row. Two changes inside one row use the same partition, so
        // that their segments cannot overlap.
        let background_width = layers.background_width(cell.width);
        let segment_row = SegmentRow {
            cell,
            row,
            start_minute: row_start,
            end_minute: row_end,
            first_visible_row: row == 0,
            last_visible_row: row + 1 == viewport.rows,
        };
        append_partitioned_segments(
            &mut segments,
            &layers.backgrounds,
            segment_row,
            cell.x,
            background_width,
            BACKGROUND_Z_ORDER,
        );
        append_partitioned_segments(
            &mut segments,
            &layers.foreground,
            segment_row,
            cell.x.saturating_add(background_width),
            cell.width.saturating_sub(background_width),
            FOREGROUND_Z_ORDER,
        );
    }
    // The painter and the hit test read this order. A short event is on top of a long one.
    segments.sort_by(|left, right| {
        left.z_order
            .cmp(&right.z_order)
            .then_with(|| left.start_minute.cmp(&right.start_minute))
            .then_with(|| left.event_index.cmp(&right.event_index))
    });
    segments
}

/// Splits the items that touch the row `row_start..row_end` into the two layers. Each layer
/// has a stable order, so that a column does not change between two draws.
fn classify_row(
    events: &[&Event],
    items: &[TimelineItem],
    row_start: u16,
    row_end: u16,
) -> RowLayers {
    let (mut backgrounds, mut foreground): (Vec<_>, Vec<_>) = items
        .iter()
        .copied()
        .filter(|item| item.start_minute < row_end && item.end_minute > row_start)
        .partition(|item| {
            item.end_minute.saturating_sub(item.start_minute) >= BACKGROUND_EVENT_MINUTES
        });
    let stable_order = |left: &TimelineItem, right: &TimelineItem| {
        left.start_minute
            .cmp(&right.start_minute)
            .then_with(|| left.end_minute.cmp(&right.end_minute))
            .then_with(|| {
                events[left.event_index]
                    .id
                    .cmp(&events[right.event_index].id)
            })
    };
    backgrounds.sort_by(stable_order);
    foreground.sort_by(stable_order);
    RowLayers {
        backgrounds,
        foreground,
    }
}

/// Splits one layer of a row into equal columns, so that no two segments of a layer overlap.
fn append_partitioned_segments(
    output: &mut Vec<TimelineSegment>,
    items: &[TimelineItem],
    segment_row: SegmentRow,
    x: u16,
    width: u16,
    z_order: u8,
) {
    let SegmentRow {
        cell,
        row,
        start_minute,
        end_minute,
        first_visible_row,
        last_visible_row,
    } = segment_row;
    if items.is_empty() || width == 0 {
        return;
    }
    let columns = u16::try_from(items.len())
        .unwrap_or(u16::MAX)
        .min(width)
        .max(1);
    let column_width = (width / columns).max(1);
    for (column, item) in (0..columns).zip(items) {
        let left = x.saturating_add(column.saturating_mul(column_width));
        let right = if column + 1 == columns {
            x.saturating_add(width)
        } else {
            left.saturating_add(column_width)
        };
        output.push(TimelineSegment {
            event_index: item.event_index,
            start_minute,
            end_minute,
            rect: Rect::new(
                left,
                cell.y.saturating_add(row),
                right.saturating_sub(left).max(1),
                1,
            ),
            z_order,
            is_long: z_order == BACKGROUND_Z_ORDER,
            continues_from_above: first_visible_row && item.start_minute < start_minute,
            continues_below: last_visible_row && item.end_minute > end_minute,
        });
    }
}
