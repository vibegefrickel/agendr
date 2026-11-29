use super::text::{time_text, truncate_width};
use super::theme::{accent_style, emphasis_style, palette};
use crate::{
    app::{App, DragPreview},
    hit_test::CalendarHitTarget,
    layout::time_of_minute,
};
use jiff::{Timestamp, tz::TimeZone};
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};

/// The rows of the preview box: two borders, the four lines and one row for a wrapped title.
const PREVIEW_ROWS: u16 = 7;

/// Draws the drag state above a calendar grid. The drag session owns the data, so a draw changes
/// no event. The box leaves the `ghosts` free, so that the target stays visible.
pub(super) fn draw_drag_preview(
    frame: &mut Frame<'_>,
    app: &App,
    preview: Option<&DragPreview>,
    content: Rect,
    ghosts: &[Rect],
) {
    let Some(preview) = preview else {
        return;
    };
    let Some(area) = preview_area(content, ghosts) else {
        return;
    };
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(preview_lines(app, preview))
            .block(
                Block::default()
                    .title(" Drag preview ")
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(palette().accent)),
            )
            .wrap(Wrap { trim: true }),
        area,
    );
}

/// Places the box in the top right corner. A ghost under that corner moves the box to the
/// bottom right corner.
fn preview_area(content: Rect, ghosts: &[Rect]) -> Option<Rect> {
    if content.width < 32 || content.height < PREVIEW_ROWS {
        return None;
    }
    let width = content.width.min(58);
    let x = content
        .x
        .saturating_add(content.width.saturating_sub(width));
    let top = Rect::new(x, content.y, width, PREVIEW_ROWS);
    if ghosts.iter().all(|ghost| !ghost.intersects(top)) {
        return Some(top);
    }
    Some(Rect::new(
        x,
        content.bottom().saturating_sub(PREVIEW_ROWS),
        width,
        PREVIEW_ROWS,
    ))
}

/// Paints one ghost rect with the event title, so that every view marks a drag target alike.
pub(super) fn draw_drag_ghost_rect(frame: &mut Frame<'_>, title: &str, rect: Rect) {
    let style = accent_style();
    frame.render_widget(Clear, rect);
    frame.render_widget(Block::default().style(style), rect);
    let label = truncate_width(&format!("▷ {title}"), usize::from(rect.width));
    frame.render_widget(
        Paragraph::new(label).style(style),
        Rect::new(rect.x, rect.y, rect.width, 1),
    );
}

/// Builds the four rows of the preview: the title, the old range, the new range and the target.
fn preview_lines(app: &App, preview: &DragPreview) -> Vec<Line<'static>> {
    let (title, from, to, target) = match preview {
        DragPreview::Timed {
            title,
            original_start,
            original_end,
            proposed_start,
            proposed_end,
            current_target,
            ..
        } => {
            let range = |start: &Timestamp, end: &Timestamp| {
                let start = start.to_zoned_datetime(app.clock.zone());
                let end = end.to_zoned_datetime(app.clock.zone());
                format!(
                    "{} {}–{}",
                    start.strftime("%a %-d %b"),
                    time_text(app, &start),
                    time_text(app, &end),
                )
            };
            (
                title,
                range(original_start, original_end),
                range(proposed_start, proposed_end),
                timed_target_label(app, current_target, proposed_start),
            )
        }
        DragPreview::AllDay {
            title,
            original_start_date,
            original_end_date_exclusive,
            proposed_start_date,
            proposed_end_date_exclusive,
            current_target,
            ..
        } => (
            title,
            format!("[{original_start_date}, {original_end_date_exclusive})"),
            format!("[{proposed_start_date}, {proposed_end_date_exclusive})"),
            drag_target_label(app, current_target),
        ),
    };
    vec![
        Line::from(Span::styled(title.clone(), emphasis_style())),
        Line::from(format!("From  {from}")),
        Line::from(format!("To    {to}")),
        Line::from(Span::styled(target, Style::default().fg(palette().muted))),
    ]
}

/// Names the target of a timed drag. A Month cell has no time, and a grab on a later day moves
/// the start away from the cell, so the label names the new start.
fn timed_target_label(app: &App, target: &CalendarHitTarget, start: &Timestamp) -> String {
    if !matches!(target, CalendarHitTarget::EmptyCalendarCell { .. }) {
        return drag_target_label(app, target);
    }
    let start = start.to_zoned_datetime(app.clock.zone());
    format!(
        "Target  {} {}",
        start.strftime("%a %-d %b"),
        time_text(app, &start)
    )
}

/// Names the target of a drag. An event target shows its title, never its internal ID.
fn drag_target_label(app: &App, target: &CalendarHitTarget) -> String {
    match target {
        CalendarHitTarget::TimedSlot { date, minute } => {
            // The slot is a wall time. UTC has no DST gap, so the conversion keeps that time.
            let slot = time_of_minute(*minute)
                .and_then(|time| date.to_datetime(time).to_zoned_datetime(TimeZone::UTC).ok());
            format!(
                "Target  {} {}",
                date.strftime("%a %-d %b"),
                slot.map_or_default(|slot| time_text(app, &slot))
            )
        }
        CalendarHitTarget::AllDayRow { date } => {
            format!("Target  all-day {date}")
        }
        CalendarHitTarget::EmptyCalendarCell { date } => {
            format!("Target  {date}")
        }
        CalendarHitTarget::ExistingEvent { event_id } => format!(
            "Target  event {}",
            app.snapshot
                .events
                .iter()
                .find(|event| event.id == *event_id)
                .map_or("", |event| event.display_title())
        ),
        // A drag never starts in the Calendar Manager, so its targets count as outside.
        CalendarHitTarget::OutsideCalendar
        | CalendarHitTarget::CalendarRow { .. }
        | CalendarHitTarget::CalendarDetails => "Target  outside calendar".into(),
    }
}

#[cfg(test)]
mod tests;
