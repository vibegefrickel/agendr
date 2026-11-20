//! The read-only form: every row as one text that scrolls by rows, like the Help.

use super::{LABEL_COLUMNS, form_inner, form_size, form_title, people_lines};
use crate::app::{App, EventForm, FormAccess, FormField};
use crate::ui::text::wrap_words;
use crate::ui::theme::palette;
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};
use tuilibr::cells::to_u16;
use tuilibr::frame::dialog_box;

/// The hint of the read-only form.
const VIEW_HINT: &str = "j/k scroll · o open · Esc close";

/// Draws the read-only form from its scroll offset. The Notes and the Location wrap over as
/// many rows as their text needs.
pub(super) fn draw_read_only_form(frame: &mut Frame<'_>, app: &App, form: &EventForm, body: Rect) {
    let inner = dialog_box(
        frame,
        body,
        form_title(form),
        form_size(body),
        Some(VIEW_HINT),
    );
    let lines = read_only_lines(app, form, value_width(inner));
    let scroll = match form.access {
        FormAccess::ReadOnly { scroll } => scroll,
        FormAccess::Editable => 0,
    };
    frame.render_widget(Paragraph::new(lines).scroll((scroll, 0)), inner);
}

/// Gives the largest scroll offset of the read-only form on top: the rows that do not fit.
pub(in crate::ui) fn form_scroll_limit(app: &App, body: Rect) -> Option<u16> {
    let form = app.event_form().filter(|form| form.is_read_only())?;
    let inner = form_inner(body);
    let lines = read_only_lines(app, form, value_width(inner));
    let rows = to_u16(lines.len());
    Some(rows.saturating_sub(inner.height))
}

/// Gives the columns of the value column, so that the draw and the scroll limit wrap alike.
fn value_width(inner: Rect) -> usize {
    usize::from(inner.width.saturating_sub(LABEL_COLUMNS)).max(1)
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
