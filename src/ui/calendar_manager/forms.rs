use crate::app::{
    App, CalendarAttribute, CalendarDeleteConfirmation, CalendarForm, CalendarFormField,
    CalendarTextForm, Modal, MutationState,
};
use crate::text_field::TextField;
use crate::ui::text::{InputRow, form_label, form_value};
use crate::ui::theme::{heading_style, palette, selection_style};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use tuilibr::frame::{dialog_box, dialog_rect};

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
        let offset = u16::try_from(index).unwrap_or(u16::MAX);
        let row = Rect::new(inner.x, inner.y.saturating_add(offset), inner.width, 1);
        let [label, value] = field_columns(row);
        let selected = index == form.selected;
        frame.render_widget(form_label(field.label(), selected), label);
        // The source field is a choice, not typed text.
        if selected && let Some(text) = form.text_field(field) {
            input_row(text).draw(frame, value, selection_style());
            continue;
        }
        let text = form.value_of(field, &app.calendar_sources);
        frame.render_widget(form_value(text, selected), value);
    }
}

/// Gives the columns of the selected text field of an open calendar form, so that the
/// viewport sync scrolls it.
pub(in crate::ui) fn calendar_form_input_width(app: &App, body: Rect) -> Option<usize> {
    let (size, text) = match app.modal()? {
        Modal::CalendarCreate(form) => (CREATE_FORM_SIZE, form.text_field(form.field())?),
        Modal::CalendarEdit(form) => (EDIT_FORM_SIZE, &form.value),
        _ => return None,
    };
    let inner = dialog_rect(body, size);
    let [_, value] = field_columns(Rect::new(inner.x, inner.y, inner.width, 1));
    Some(input_row(text).field_width(value.width))
}

/// The size of the create form box, so that the draw and the input width agree.
const CREATE_FORM_SIZE: (u16, u16) = (66, 13);

/// The size of the rename and the color form box, so that the draw and the input width agree.
const EDIT_FORM_SIZE: (u16, u16) = (64, 8);

/// Splits a form row into the label and the value.
fn field_columns(row: Rect) -> [Rect; 2] {
    Layout::horizontal([Constraint::Length(12), Constraint::Min(12)]).areas(row)
}

/// Builds the input row of a text value. The row style gives the text its color.
fn input_row(text: &TextField) -> InputRow<'_> {
    InputRow::new(Span::raw(""), text, Style::default())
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

/// Draws the rename or the color form. The attribute of the form gives the labels and the hint.
pub(in crate::ui) fn draw_calendar_edit_form(
    frame: &mut Frame<'_>,
    app: &App,
    form: &CalendarTextForm,
    body: Rect,
) {
    let (title, label) = match form.attribute {
        CalendarAttribute::Title => ("Rename Calendar", "Title:"),
        CalendarAttribute::Color => ("Change Calendar Color", "Color:"),
    };
    let inner = dialog_box(
        frame,
        body,
        title,
        EDIT_FORM_SIZE,
        Some("Ctrl-S save · Esc cancel"),
    );
    let [label_column, value] = field_columns(Rect::new(inner.x, inner.y, inner.width, 1));
    frame.render_widget(Paragraph::new(label).style(heading_style()), label_column);
    input_row(&form.value).draw(frame, value, selection_style());
    let hint = match form.attribute {
        CalendarAttribute::Title => Paragraph::new("The calendar ID remains unchanged.")
            .style(Style::default().fg(palette().muted)),
        CalendarAttribute::Color if app.mutation_state == MutationState::Saving => {
            Paragraph::new(Line::from(Span::styled("Changing color…", heading_style())))
        }
        CalendarAttribute::Color => Paragraph::new(Line::from(Span::styled(
            "Use the canonical #RRGGBB value.",
            Style::default().fg(palette().muted),
        ))),
    };
    frame.render_widget(hint, Rect::new(inner.x, inner.y + 2, inner.width, 1));
}

/// Draws the delete question, or the progress text while the delete runs.
pub(in crate::ui) fn draw_calendar_delete_confirm(
    frame: &mut Frame<'_>,
    app: &App,
    confirmation: &CalendarDeleteConfirmation,
    body: Rect,
) {
    let deleting = app.mutation_state == MutationState::Deleting;
    let lines = if deleting {
        vec![
            Line::from(Span::styled("Deleting calendar…", heading_style())),
            Line::from(""),
            Line::from(confirmation.title.clone()),
        ]
    } else {
        vec![
            Line::from(format!("Delete calendar “{}”?", confirmation.title)),
            Line::from(""),
            Line::from("This action removes the calendar from its EventKit source"),
            Line::from("and may remove the events contained in it."),
        ]
    };
    let inner = dialog_box(
        frame,
        body,
        "Delete Calendar",
        (62, 8),
        (!deleting).then_some("y delete · n / Esc cancel"),
    );
    frame.render_widget(
        Paragraph::new(lines)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true }),
        inner,
    );
}
