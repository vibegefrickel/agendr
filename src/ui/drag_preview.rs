use super::text::time_text;
use super::theme::{emphasis_style, palette};
use crate::{
    app::{App, DragPreview},
    hit_test::CalendarHitTarget,
};
use chrono::{DateTime, Utc};
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
};

/// Draws the drag state above a calendar grid. The drag session owns the data, so a draw changes
/// no event.
pub(super) fn draw_drag_preview(frame: &mut Frame<'_>, app: &App, content: Rect) {
    let Some(preview) = app.drag_preview() else {
        return;
    };
    if content.width < 32 || content.height < 7 {
        return;
    }
    let width = content.width.min(58);
    let area = Rect::new(
        content
            .x
            .saturating_add(content.width.saturating_sub(width)),
        content.y,
        width,
        7,
    );
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(preview_lines(app, &preview))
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

/// Builds the four rows of the preview: the title, the old range, the new range and the target.
fn preview_lines(app: &App, preview: &DragPreview) -> Vec<Line<'static>> {
    let (title, from, to, current_target) = match preview {
        DragPreview::Timed {
            title,
            original_start,
            original_end,
            proposed_start,
            proposed_end,
            current_target,
            ..
        } => {
            let range = |start: &DateTime<Utc>, end: &DateTime<Utc>| {
                let start = start.with_timezone(&app.clock.zone());
                let end = end.with_timezone(&app.clock.zone());
                format!(
                    "{} {}–{}",
                    start.format("%a %-d %b"),
                    time_text(app, &start),
                    time_text(app, &end),
                )
            };
            (
                title,
                range(original_start, original_end),
                range(proposed_start, proposed_end),
                current_target,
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
            current_target,
        ),
    };
    vec![
        Line::from(Span::styled(title.clone(), emphasis_style())),
        Line::from(format!("From  {from}")),
        Line::from(format!("To    {to}")),
        Line::from(Span::styled(
            drag_target_label(app, current_target),
            Style::default().fg(palette().muted),
        )),
    ]
}

/// Names the target of a drag. An event target shows its title, never its internal ID.
fn drag_target_label(app: &App, target: &CalendarHitTarget) -> String {
    match target {
        CalendarHitTarget::TimedSlot { date, minute } => format!(
            "Target  {} {:02}:{:02}",
            date.format("%a %-d %b"),
            minute / 60,
            minute % 60
        ),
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
        CalendarHitTarget::OutsideCalendar => "Target  outside calendar".into(),
    }
}

#[cfg(test)]
mod tests;
