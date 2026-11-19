use crate::{
    app::App,
    insert_line::InsertLineDraft,
    model::EventTimeInput,
    text_field::TextField,
    ui::{
        text::{
            InputRow, centered_fixed, popup_block, set_cursor, time_text, truncate_display_width,
        },
        theme::{heading_style, palette},
    },
};
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};

/// The smallest height of the popup: 2 borders, 2 padding rows, the input, a blank row, 6
/// preview rows, a blank row and 2 warning rows. The popup keeps this height while the user
/// types. If the input or the warnings need more rows, it grows.
const MIN_HEIGHT: u16 = 15;

/// The columns of the borders and the padding of `popup_block`.
const FRAME_WIDTH: u16 = 4;

/// The columns of a preview label, for example "Location    ".
const LABEL_WIDTH: usize = 12;

/// The share of the body width that the popup takes.
const WIDTH_PERCENT: u16 = 82;

/// The text of a part that the line does not fill.
const EMPTY: &str = "—";

/// Draws the insert line of the active date with the preview of its draft and its warnings.
pub(in crate::ui) fn draw_insert_line(
    frame: &mut Frame<'_>,
    app: &App,
    input: &TextField,
    body: Rect,
) {
    let width = popup_width(body);
    let value_width = usize::from(width.saturating_sub(FRAME_WIDTH)).saturating_sub(LABEL_WIDTH);
    let preview = app.insert_line_preview();
    let (input_line, cursor) = input_row(input).line(width.saturating_sub(FRAME_WIDTH));
    let mut lines = vec![input_line, Line::from("")];
    if let Some(draft) = &preview.draft {
        lines.extend(preview_lines(app, draft, value_width));
        lines.push(Line::from(""));
    }
    lines.extend(
        preview
            .warnings
            .into_iter()
            .map(|warning| Line::from(Span::styled(warning, Style::default().fg(palette().error)))),
    );
    let title = format!(" New event on {} ", app.active_date.format("%A, %-d %B %Y"));
    let paragraph = Paragraph::new(lines).wrap(Wrap { trim: true });
    // The input and the warnings wrap. The measure keeps the last warning above the border.
    let needed = paragraph
        .clone()
        .block(popup_block(&title))
        .line_count(width);
    let height = u16::try_from(needed).unwrap_or(u16::MAX).max(MIN_HEIGHT);
    let area = centered_fixed(body, width, height);
    frame.render_widget(Clear, area);
    let block = popup_block(&title);
    let inner = block.inner(area);
    frame.render_widget(paragraph.block(block), area);
    set_cursor(frame, inner, cursor);
}

/// Gives the columns of the typed line, so that the viewport sync scrolls it.
pub(in crate::ui) fn insert_line_input_width(input: &TextField, body: Rect) -> usize {
    input_row(input).field_width(popup_width(body).saturating_sub(FRAME_WIDTH))
}

/// Gives the width of the popup. Only the body sets it, so that the input keeps its width
/// while the preview changes.
fn popup_width(body: Rect) -> u16 {
    (body.width.saturating_mul(WIDTH_PERCENT) / 100)
        .max(20)
        .min(body.width)
}

/// Builds the input row: the prompt and the typed line.
fn input_row(input: &TextField) -> InputRow<'_> {
    InputRow::new(
        Span::styled("> ", heading_style()),
        input,
        Style::default().fg(palette().text),
    )
}

/// Lists the parsed parts, so that the user sees what `Enter` saves.
/// Each value takes one row, so that a long value cannot push the warnings out of the popup.
fn preview_lines(app: &App, draft: &InsertLineDraft, value_width: usize) -> Vec<Line<'static>> {
    let calendar = app
        .snapshot
        .calendars
        .iter()
        .find(|calendar| calendar.id == draft.calendar_id)
        .map_or(EMPTY, |calendar| calendar.title.as_str());
    let or_empty = |text: &str| {
        if text.is_empty() {
            EMPTY.to_owned()
        } else {
            text.to_owned()
        }
    };
    [
        ("Date", app.active_date.format("%a %-d %b %Y").to_string()),
        ("Time", time_range_text(app, &draft.time)),
        ("Title", or_empty(&draft.title)),
        (
            "Location",
            or_empty(draft.location.as_deref().unwrap_or("")),
        ),
        ("Notes", or_empty(draft.notes.as_deref().unwrap_or(""))),
        ("Calendar", calendar.to_owned()),
    ]
    .into_iter()
    .map(|(label, value)| {
        Line::from(vec![
            Span::styled(
                format!("{label:<LABEL_WIDTH$}"),
                Style::default().fg(palette().muted),
            ),
            Span::raw(truncate_display_width(&value, value_width)),
        ])
    })
    .collect()
}

/// Formats the time range in the zone of the app. An end on the next day says so.
fn time_range_text(app: &App, time: &EventTimeInput) -> String {
    let EventTimeInput::Timed { start, end } = time else {
        return "All day".into();
    };
    let zone = app.clock.zone();
    let (start, end) = (start.with_timezone(&zone), end.with_timezone(&zone));
    let next_day = if end.date_naive() > start.date_naive() {
        " (next day)"
    } else {
        ""
    };
    format!(
        "{} – {}{next_day}",
        time_text(app, &start),
        time_text(app, &end)
    )
}

#[cfg(test)]
mod tests;
