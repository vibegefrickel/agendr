//! The layers that need no `EventKit` connection: the cache, the snapshot, the app and the
//! renderer.

use super::{DiagnosticDay, print_event_diagnostic};
use agendr::{
    app::{App, Zoom},
    cache::{Cache, DateRange},
    config::Config,
    hit_test::{CalendarHitGeometry, ScreenRect},
    layout::{PositionedItem, TimelineItem, item_for_day_in, layout_overlaps},
    model::{Event as CalendarEvent, Snapshot, instant},
    ui,
};
use anyhow::{Context, Result};
use ratatui::layout::Rect;
use std::collections::BTreeMap;
use std::io::{self, Write};

/// A timed event placement, so the report can compare layout lanes with drawn rectangles.
pub(super) struct TimelineRectangle {
    pub(super) title: String,
    pub(super) lane: u16,
    pub(super) lanes: u16,
    pub(super) rect: Option<ScreenRect>,
    pub(super) in_bounds: bool,
}

/// The counts of the local layers, in the order of the report table.
struct LayerCounts {
    cache_rows: usize,
    snapshot_day: usize,
    visible_day: usize,
    agenda_day: usize,
    timed_items: usize,
    overlap_placements: usize,
    all_day_rectangles: usize,
    timed_rectangles: usize,
    coverage: bool,
}

/// Reports the cache, snapshot and renderer layers, which need no `EventKit` connection.
pub(super) fn print_local_layers(
    out: &mut impl Write,
    config: &Config,
    cache: &Cache,
    day: &DiagnosticDay,
) -> Result<()> {
    let DiagnosticDay {
        date, start, end, ..
    } = *day;
    let snapshot = cache.load_snapshot().context("loading cached snapshot")?;
    let cache_rows = cache.events_intersecting_diagnostic_day(start, end, date, day.next_date)?;
    let snapshot_day = snapshot
        .events
        .iter()
        .filter(|event| day.contains(event))
        .count();
    let mut day_app = App::with_clock(config.clone(), snapshot.clone(), day.clock.clone());
    day_app.zoom = Zoom::Days(1);
    day_app.active_date = date;
    let visible_day = day_app.visible_events();
    let day_items = timed_day_items(day, &visible_day);
    let timeline_items = layout_overlaps(&day_items);
    let (timed_rectangles, all_day_rectangles, timeline_rectangles) =
        renderer_rectangles(&day_app, &visible_day, &timeline_items);
    let agenda_day = agenda_count(config, snapshot, day);
    let counts = LayerCounts {
        cache_rows: cache_rows.len(),
        snapshot_day,
        visible_day: visible_day.len(),
        agenda_day,
        timed_items: day_items.len(),
        overlap_placements: timeline_items.len(),
        all_day_rectangles,
        timed_rectangles,
        coverage: cache.range_is_fetched(start, end)?,
    };
    let missing_ranges = cache.missing_ranges(start, end)?;

    print_layer_counts(out, day, &counts, &missing_ranges)?;
    print_timeline_rectangles(out, &timeline_rectangles)?;

    writeln!(out, "\nCached events touching {date}:")?;
    print_event_diagnostic(
        out,
        &cache_rows,
        &day_app.snapshot.calendars,
        &day.clock.zone(),
    )?;
    Ok(())
}

/// Places the timed events of the day view, as the timeline does.
fn timed_day_items(day: &DiagnosticDay, visible_day: &[&CalendarEvent]) -> Vec<TimelineItem> {
    visible_day
        .iter()
        .enumerate()
        .filter(|(_, event)| !event.all_day)
        .filter_map(|(index, event)| {
            item_for_day_in(
                &day.clock.zone(),
                index,
                event.start,
                event.end,
                false,
                day.date,
            )
        })
        .collect()
}

/// Counts the agenda events on the day. The agenda filters on its own, so it has its own app.
fn agenda_count(config: &Config, snapshot: Snapshot, day: &DiagnosticDay) -> usize {
    let mut agenda_app = App::with_clock(config.clone(), snapshot, day.clock.clone());
    agenda_app.zoom = Zoom::Agenda;
    agenda_app.active_date = day.date;
    agenda_app
        .visible_events()
        .into_iter()
        .filter(|event| day.contains(event))
        .count()
}

/// Prints the table of layer counts, so that a lost event shows as a drop between two rows.
fn print_layer_counts(
    out: &mut impl Write,
    day: &DiagnosticDay,
    counts: &LayerCounts,
    missing_ranges: &[DateRange],
) -> io::Result<()> {
    let DiagnosticDay {
        date, start, end, ..
    } = *day;
    writeln!(out, "Event pipeline diagnostic: {date} (local day)")?;
    writeln!(
        out,
        "Local transport range: [{} , {})",
        instant::rfc3339(start),
        instant::rfc3339(end)
    )?;
    writeln!(out, "\nLayer                         Count")?;
    writeln!(out, "-------------------------------------")?;
    let coverage = if counts.coverage {
        "complete"
    } else {
        "incomplete"
    };
    let rows = [
        ("Cache rows (direct SQLite)", counts.cache_rows.to_string()),
        ("Snapshot events", counts.snapshot_day.to_string()),
        (
            "Calendar-enabled events",
            format!(
                "{} (before filter: {})",
                counts.visible_day, counts.cache_rows
            ),
        ),
        ("visible_events Day", counts.visible_day.to_string()),
        ("Agenda candidates for day", counts.agenda_day.to_string()),
        ("Timed timeline items", counts.timed_items.to_string()),
        (
            "Timed overlap placements",
            counts.overlap_placements.to_string(),
        ),
        ("All-day items", counts.all_day_rectangles.to_string()),
        (
            "Rendered timed rectangles",
            counts.timed_rectangles.to_string(),
        ),
        ("Day cache coverage", coverage.to_owned()),
        ("Missing cache ranges", missing_ranges.len().to_string()),
    ];
    for (label, value) in rows {
        writeln!(out, "{label:<31}{value}")?;
    }
    for range in missing_ranges {
        writeln!(
            out,
            "  missing [{} , {})",
            instant::rfc3339(range.start),
            instant::rfc3339(range.end)
        )?;
    }
    Ok(())
}

/// Lays out the day view at a fixed size, so the report shows what the renderer draws.
pub(super) fn renderer_rectangles(
    day_app: &App,
    visible_day: &[&CalendarEvent],
    timeline_items: &[PositionedItem],
) -> (usize, usize, Vec<TimelineRectangle>) {
    let geometry = ui::calendar_hit_geometry(day_app, Rect::new(0, 0, 160, 60));
    let Some(CalendarHitGeometry::Day(geometry)) = geometry else {
        return (0, 0, Vec::new());
    };
    let timed_regions = geometry
        .event_regions
        .iter()
        .filter(|region| {
            day_app
                .snapshot
                .events
                .iter()
                .find(|event| event.id == region.event_id)
                .is_some_and(|event| !event.all_day)
        })
        .collect::<Vec<_>>();
    // The renderer draws one region per 15-minute row. One rectangle per event makes the count
    // match the overlap placements.
    let mut timed_events = BTreeMap::<&str, ScreenRect>::new();
    for region in &timed_regions {
        timed_events
            .entry(region.event_id.as_str())
            .and_modify(|rect| *rect = union(*rect, region.rect))
            .or_insert(region.rect);
    }
    let rectangles = timeline_items
        .iter()
        .map(|positioned| {
            let event = visible_day[positioned.event_index];
            let rect = timed_events.get(event.id.as_str()).copied();
            let in_bounds = rect.is_some_and(|rect| {
                rect.width > 0
                    && rect.height > 0
                    && rect.x >= geometry.timed_area.x
                    && rect.x.saturating_add(rect.width)
                        <= geometry
                            .timed_area
                            .x
                            .saturating_add(geometry.timed_area.width)
                    && rect.y >= geometry.timed_area.y
                    && rect.y.saturating_add(rect.height)
                        <= geometry
                            .timed_area
                            .y
                            .saturating_add(geometry.timed_area.height)
            });
            TimelineRectangle {
                title: event.title.replace(['\n', '\r'], " "),
                lane: positioned.column,
                lanes: positioned.columns,
                rect,
                in_bounds,
            }
        })
        .collect::<Vec<_>>();
    (
        timed_events.len(),
        geometry
            .event_regions
            .len()
            .saturating_sub(timed_regions.len()),
        rectangles,
    )
}

/// Gives the smallest rectangle that holds both rectangles.
fn union(first: ScreenRect, second: ScreenRect) -> ScreenRect {
    let x = first.x.min(second.x);
    let y = first.y.min(second.y);
    let right = first
        .x
        .saturating_add(first.width)
        .max(second.x.saturating_add(second.width));
    let bottom = first
        .y
        .saturating_add(first.height)
        .max(second.y.saturating_add(second.height));
    ScreenRect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    }
}

/// Shows clipped placements apart from drawn ones, because clipping hides events.
pub(super) fn print_timeline_rectangles(
    out: &mut impl Write,
    rectangles: &[TimelineRectangle],
) -> io::Result<()> {
    writeln!(out, "\nRenderer-aligned timed rectangles:")?;
    if rectangles.is_empty() {
        writeln!(out, "  unavailable (timeline geometry was not produced)")?;
        return Ok(());
    }
    for rectangle in rectangles {
        let TimelineRectangle {
            title,
            lane,
            lanes,
            rect,
            in_bounds,
        } = rectangle;
        match rect {
            Some(rect) => writeln!(
                out,
                "  title={title} | lane={lane}/{lanes} | x={} y={} width={} height={} | in-bounds={in_bounds}",
                rect.x, rect.y, rect.width, rect.height,
            )?,
            None => writeln!(
                out,
                "  title={title} | lane={lane}/{lanes} | rectangle=clipped | in-bounds=false"
            )?,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::union;
    use agendr::hit_test::ScreenRect;

    /// When the first rectangle is not the outer one, the union still spans both.
    #[test]
    fn the_union_of_two_rectangles_spans_both() {
        let upper = ScreenRect {
            x: 4,
            y: 2,
            width: 3,
            height: 1,
        };
        let lower_left = ScreenRect {
            x: 1,
            y: 5,
            width: 2,
            height: 2,
        };
        let expected = ScreenRect {
            x: 1,
            y: 2,
            width: 6,
            height: 5,
        };
        assert_eq!(union(upper, lower_left), expected);
        assert_eq!(union(lower_left, upper), expected);
    }

    /// A rectangle inside another one does not grow the union.
    #[test]
    fn the_union_with_an_inner_rectangle_is_the_outer_one() {
        let outer = ScreenRect {
            x: 0,
            y: 0,
            width: 10,
            height: 8,
        };
        let inner = ScreenRect {
            x: 3,
            y: 3,
            width: 2,
            height: 2,
        };
        assert_eq!(union(outer, inner), outer);
    }
}
