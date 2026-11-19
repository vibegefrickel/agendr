//! The read-only form: every row as one text that scrolls by rows, like the Help.

use super::{LABEL_COLUMNS, form_area, form_block, people_lines};
use crate::app::{App, EventForm, FormAccess, FormField};
use crate::ui::text::wrap_words;
use crate::ui::theme::palette;
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Paragraph},
};

/// Draws the read-only form from its scroll offset. The Notes and the Location wrap over as
/// many rows as their text needs.
pub(super) fn draw_read_only_form(frame: &mut Frame<'_>, app: &App, form: &EventForm, body: Rect) {
    let area = form_area(frame.area(), body);
    frame.render_widget(Clear, area);
    let (lines, block) = read_only_text(app, form, area);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let scroll = match form.access {
        FormAccess::ReadOnly { scroll } => scroll,
        FormAccess::Editable => 0,
    };
    frame.render_widget(Paragraph::new(lines).scroll((scroll, 0)), inner);
}

/// Gives the largest scroll offset of the read-only form on top: the rows that do not fit.
pub(in crate::ui) fn form_scroll_limit(app: &App, frame_area: Rect, body: Rect) -> Option<u16> {
    let form = app.event_form().filter(|form| form.is_read_only())?;
    let area = form_area(frame_area, body);
    let (lines, block) = read_only_text(app, form, area);
    let rows = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    Some(rows.saturating_sub(block.inner(area).height))
}

/// Gives the lines of the read-only form and its frame, so that the draw and the scroll limit
/// agree.
fn read_only_text(
    app: &App,
    form: &EventForm,
    area: Rect,
) -> (Vec<Line<'static>>, ratatui::widgets::Block<'static>) {
    // The frame has the same columns with each vertical padding.
    let width = form_block(form, area, u16::MAX).inner(area).width;
    let value_width = usize::from(width.saturating_sub(LABEL_COLUMNS)).max(1);
    let lines = read_only_lines(app, form, value_width);
    let rows = u16::try_from(lines.len()).unwrap_or(u16::MAX);
    (lines, form_block(form, area, rows))
}

/// Gives every row of the form: the fields, the people after the URL and the repeat summary.
fn read_only_lines(app: &App, form: &EventForm, value_width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    for field in form.visible_fields() {
        let value = form.value_of(field, &app.snapshot.calendars);
        if matches!(field, FormField::Notes | FormField::Location) {
            lines.extend(wrapped_lines(field.label(), &value, value_width));
        } else {
            lines.push(labelled_line(field.label(), value));
        }
        if field == FormField::Url {
            lines.extend(people_lines(form, usize::MAX).map(|(label, value)| {
                let mut line = value;
                line.spans.insert(0, label_span(label));
                line
            }));
        }
    }
    lines.push(Line::from(Span::styled(
        format!("Repeat summary: {}", form.recurrence.summary()),
        Style::default().fg(palette().muted),
    )));
    lines
}

/// Gives the rows of a text with line breaks, each line wrapped into the value column. Only
/// the first row shows the label.
fn wrapped_lines(label: &str, text: &str, value_width: usize) -> Vec<Line<'static>> {
    let rows = text
        .lines()
        .flat_map(|line| {
            let wrapped = wrap_words(line, value_width);
            if wrapped.is_empty() {
                vec![String::new()]
            } else {
                wrapped
            }
        })
        .collect::<Vec<_>>();
    if rows.is_empty() {
        return vec![labelled_line(label, String::new())];
    }
    rows.into_iter()
        .enumerate()
        .map(|(index, row)| labelled_line(if index == 0 { label } else { "" }, row))
        .collect()
}

/// Gives one row with the label in the label column and the plain value after it.
fn labelled_line(label: &str, value: String) -> Line<'static> {
    Line::from(vec![
        label_span(label),
        Span::styled(value, Style::default().fg(palette().text)),
    ])
}

/// Gives the label column of a row. An empty label leaves the column blank.
fn label_span(label: &str) -> Span<'static> {
    let text = if label.is_empty() {
        String::new()
    } else {
        format!("{label}:")
    };
    Span::styled(
        format!("{text:<width$}", width = usize::from(LABEL_COLUMNS)),
        Style::default().fg(palette().muted),
    )
}

#[cfg(test)]
mod tests;
