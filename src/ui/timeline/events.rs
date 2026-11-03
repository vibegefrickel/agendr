use super::compact_week_labels;
use crate::{
    app::{App, ClockZone},
    layout::{
        LongEventPaint, LongEventVisualRun, TimelineLayout, TimelineSegment, long_event_paints,
        long_event_visual_runs, timed_items, timeline_segments,
    },
    model::Event,
    ui::{
        text::{fit_timeline_label, time_text},
        theme::{event_color, event_style, long_event_style, palette},
    },
};
use chrono::{DateTime, Timelike};
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    widgets::{Block, Paragraph, Wrap},
};
use std::collections::HashSet;

/// Paints the timed events per day, because each day column has its own segment layout.
pub(super) fn draw_timeline_events(
    frame: &mut Frame<'_>,
    app: &App,
    events: &[&Event],
    layout: &TimelineLayout,
) {
    let now = app.clock.zoned_now();
    let mut labeled_long_events = HashSet::new();
    for (day_index, day) in layout.days.iter().enumerate() {
        let cell = layout.day_cell(day_index);
        if *day == now.date_naive() {
            draw_now_marker(frame, &now, layout, cell);
        }
        let items = timed_items(app.clock.zone(), events, *day);
        let segments = timeline_segments(events, &items, cell, layout.viewport);
        let paints = long_event_paints(
            &long_event_visual_runs(&segments),
            layout.days.len() == 1,
            cell,
            &mut labeled_long_events,
        );
        draw_long_event_runs(frame, app, events, &paints);
        draw_foreground_segments(frame, app, events, layout, &segments);
    }
}

/// Paints the line of the current time in the column of today.
fn draw_now_marker(
    frame: &mut Frame<'_>,
    now: &DateTime<ClockZone>,
    layout: &TimelineLayout,
    cell: Rect,
) {
    let minute = u16::try_from(now.hour() * 60 + now.minute()).unwrap_or(u16::MAX);
    let Some(row) = layout.viewport.row_for(minute) else {
        return;
    };
    frame.render_widget(
        Paragraph::new("━━━━ now").style(
            Style::default()
                .fg(palette().error)
                .add_modifier(Modifier::BOLD),
        ),
        Rect::new(cell.x, cell.y + row, cell.width, 1),
    );
}

/// Paints the short events over the long ones. Each segment is one row high.
fn draw_foreground_segments(
    frame: &mut Frame<'_>,
    app: &App,
    events: &[&Event],
    layout: &TimelineLayout,
    segments: &[TimelineSegment],
) {
    let compact = compact_week_labels(layout);
    let mut labeled_events = HashSet::new();
    for positioned in segments.iter().filter(|segment| !segment.is_long) {
        debug_assert!(positioned.end_minute > positioned.start_minute);
        let rect = positioned.rect;
        let event = events[positioned.event_index];
        let selected = positioned.event_index == app.selected_event;
        let color = event_color(app, event);
        let first_segment = labeled_events.insert(positioned.event_index);
        let mut label = foreground_label(event.display_title(), selected, first_segment);
        if compact {
            label = fit_timeline_label(&label, rect.width);
        }
        // A Paragraph writes only its glyphs. The fill clears the cells of an earlier event.
        let style = event_style(color, selected);
        frame.render_widget(Block::default().style(style), rect);
        frame.render_widget(
            Paragraph::new(label).wrap(Wrap { trim: true }).style(style),
            rect,
        );
    }
}

/// Builds the label of a one-row event. Only its first segment shows the label.
pub(super) fn foreground_label(title: &str, selected: bool, first_segment: bool) -> String {
    if !first_segment {
        return String::new();
    }
    // A bare bullet makes a short event look dropped by the overlap layout.
    let marker = if selected { "▶ " } else { "• " };
    format!("{marker}{title}")
}

/// Paints the rails and the labels of the long events.
fn draw_long_event_runs(
    frame: &mut Frame<'_>,
    app: &App,
    events: &[&Event],
    paints: &[LongEventPaint],
) {
    for paint in paints {
        let run = &paint.run;
        let event = events[run.event_index];
        let selected = run.event_index == app.selected_event;
        let style = long_event_style(selected);
        if let Some(rail) = paint.rail {
            frame.render_widget(
                Paragraph::new(long_day_rail_text(run))
                    .style(style)
                    .wrap(Wrap { trim: true }),
                rail,
            );
        }
        let Some(label_area) = paint.label else {
            continue;
        };
        let times = format!(
            "{}–{}",
            time_text(app, &event.start.with_timezone(&app.clock.zone())),
            time_text(app, &event.end.with_timezone(&app.clock.zone()))
        );
        let marker = if selected { "▶ " } else { "" };
        let label = if paint.rail.is_some() {
            format!(" {marker}{}  {times}", event.display_title())
        } else {
            let continuation = if run.clipped_top { "↑ " } else { "" };
            fit_timeline_label(
                &format!("{marker}{continuation}{}  {times}", event.display_title()),
                label_area.width,
            )
        };
        frame.render_widget(
            Paragraph::new(label).wrap(Wrap { trim: true }).style(style),
            label_area,
        );
    }
}

/// Builds the rail glyphs, one per row. An arrow marks a run that continues out of the view.
pub(super) fn long_day_rail_text(run: &LongEventVisualRun) -> String {
    let mut text = String::new();
    for row in 0..run.rect.height {
        let glyph = if row == 0 {
            if run.clipped_top { "↑" } else { "┌" }
        } else if row + 1 == run.rect.height {
            if run.clipped_bottom { "↓" } else { "└" }
        } else {
            "│"
        };
        if row > 0 {
            text.push('\n');
        }
        text.push_str(glyph);
    }
    text
}
