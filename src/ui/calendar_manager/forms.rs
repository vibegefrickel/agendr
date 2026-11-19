use crate::app::{
    App, CalendarAttribute, CalendarDeleteConfirmation, CalendarForm, CalendarFormField,
    CalendarTextForm, Modal, MutationState,
};
use crate::text_field::TextField;
use crate::ui::text::{InputRow, centered_fixed, fit_into, form_label, form_value, popup_block};
use crate::ui::theme::{heading_style, palette, selection_style};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};

/// Draws the create form with its fields and the list of sources.
pub(in crate::ui) fn draw_calendar_create_form(
    frame: &mut Frame<'_>,
    app: &App,
    form: &CalendarForm,
    body: Rect,
) {
    let area = create_form_area(frame.area(), body);
    frame.render_widget(Clear, area);
    let block = popup_block(" Create Calendar ");
    let inner = block.inner(area);
    frame.render_widget(block, area);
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
pub(in crate::ui) fn calendar_form_input_width(
    app: &App,
    frame_area: Rect,
    body: Rect,
) -> Option<usize> {
    let (area, text) = match app.modal()? {
        Modal::CalendarCreate(form) => (
            create_form_area(frame_area, body),
            form.text_field(form.field())?,
        ),
        Modal::CalendarEdit(form) => (edit_form_area(frame_area, body), &form.value),
        _ => return None,
    };
    let inner = popup_block("").inner(area);
    let [_, value] = field_columns(Rect::new(inner.x, inner.y, inner.width, 1));
    Some(input_row(text).field_width(value.width))
}

/// The one rect of the create form, so that the draw and the input width agree.
fn create_form_area(frame_area: Rect, body: Rect) -> Rect {
    fit_into(
        centered_fixed(
            frame_area,
            66.min(frame_area.width),
            13.min(frame_area.height),
        ),
        body,
    )
}

/// The one rect of the rename and the color form, so that the draw and the input width agree.
fn edit_form_area(frame_area: Rect, body: Rect) -> Rect {
    fit_into(
        centered_fixed(
            frame_area,
            64.min(frame_area.width),
            8.min(frame_area.height),
        ),
        body,
    )
}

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
    let area = edit_form_area(frame.area(), body);
    frame.render_widget(Clear, area);
    let (title, label) = match form.attribute {
        CalendarAttribute::Title => (" Rename Calendar ", "Title:"),
        CalendarAttribute::Color => (" Change Calendar Color ", "Color:"),
    };
    let block = popup_block(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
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
    let area = fit_into(
        centered_fixed(
            frame.area(),
            62.min(frame.area().width),
            10.min(frame.area().height),
        ),
        body,
    );
    frame.render_widget(Clear, area);
    let body = if app.mutation_state == MutationState::Deleting {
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
            Line::from(""),
            Line::from(Span::styled(
                "[y] Delete   [n] Cancel   [Esc] Cancel",
                Style::default().fg(palette().muted),
            )),
        ]
    };
    frame.render_widget(
        Paragraph::new(body)
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true })
            .block(popup_block(" Delete Calendar ")),
        area,
    );
}
