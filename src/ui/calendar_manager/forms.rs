use crate::app::{App, CalendarForm, CalendarFormField, Modal};
use crate::ui::text::{draw_selected_input, form_label, form_value, input_view};
use crate::ui::theme::palette;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use tuilibr::cells::to_u16;
use tuilibr::frame::{
    DIALOG_FRAME_COLUMNS, DIALOG_FRAME_ROWS, TextFieldView, dialog_box, dialog_rect,
    text_field_width,
};
use tuilibr::text_field::TextField;

/// Draws the create form with its fields and the list of sources.
pub(in crate::ui) fn draw_calendar_create_form(
    frame: &mut Frame<'_>,
    app: &App,
    form: &CalendarForm,
    body: Rect,
) {
    let inner = dialog_box(
        frame,
        body,
        "Create Calendar",
        CREATE_FORM_SIZE,
        Some("Tab field · ←/→ source · Ctrl-S save · Esc cancel"),
    );
    draw_create_fields(frame, app, form, inner);
    let sources_area = Rect::new(
        inner.x,
        inner.y + 4,
        inner.width,
        inner.height.saturating_sub(4),
    );
    frame.render_widget(
        Paragraph::new(source_rows(app, form)).wrap(Wrap { trim: true }),
        sources_area,
    );
}

/// Draws one row per field of the create form: the label and the value.
fn draw_create_fields(frame: &mut Frame<'_>, app: &App, form: &CalendarForm, inner: Rect) {
    for (index, field) in CalendarFormField::ALL.iter().copied().enumerate() {
        let offset = to_u16(index);
        let row = Rect::new(inner.x, inner.y.saturating_add(offset), inner.width, 1);
        let [label, value] = field_columns(row);
        let selected = index == form.selected;
        frame.render_widget(form_label(field.label(), selected), label);
        // The source field is a choice, not typed text.
        if selected && let Some(text) = form.text_field(field) {
            draw_selected_input(frame, value, &input_row(text));
            continue;
        }
        let text = form.value_of(field, &app.calendar_sources);
        frame.render_widget(form_value(text, selected), value);
    }
}

/// Gives the columns of the selected text field of the create form, so that the
/// viewport sync scrolls it.
pub(in crate::ui) fn calendar_form_input_width(app: &App, body: Rect) -> Option<usize> {
    let Some(Modal::CalendarCreate(form)) = app.modal() else {
        return None;
    };
    let text = form.text_field(form.field())?;
    let inner = dialog_rect(body, CREATE_FORM_SIZE);
    let [_, value] = field_columns(Rect::new(inner.x, inner.y, inner.width, 1));
    Some(text_field_width(value, &input_row(text).prefix))
}

/// The size of the create form box: a body of 62 columns and 9 rows plus the frame. The draw and
/// the input width read it, so they agree.
const CREATE_FORM_SIZE: (u16, u16) = (62 + DIALOG_FRAME_COLUMNS, 9 + DIALOG_FRAME_ROWS);

/// Splits a form row into the label and the value.
fn field_columns(row: Rect) -> [Rect; 2] {
    Layout::horizontal([Constraint::Length(12), Constraint::Min(12)]).areas(row)
}

/// Builds the input row of a text value. The row style gives the text its color.
fn input_row(text: &TextField) -> TextFieldView<'_> {
    input_view(Span::raw(""), text, Style::default())
}

/// Lists the sources of the create form. The chosen source has the marker and the accent.
fn source_rows(app: &App, form: &CalendarForm) -> Vec<Line<'static>> {
    app.calendar_sources
        .iter()
        .enumerate()
        .map(|(index, source)| {
            let chosen = form.source_index == Some(index);
            Line::from(Span::styled(
                format!(
                    "{} {} ({}){}",
                    if chosen { "▶" } else { " " },
                    source.title,
                    source.source_type,
                    if source.is_writable {
                        ""
                    } else {
                        "  unavailable"
                    }
                ),
                Style::default().fg(if chosen {
                    palette().accent
                } else {
                    palette().muted
                }),
            ))
        })
        .collect()
}
