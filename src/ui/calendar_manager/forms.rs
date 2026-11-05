use crate::app::{
    App, CalendarAttribute, CalendarDeleteConfirmation, CalendarForm, CalendarFormField,
    CalendarTextForm, MutationState,
};
use crate::ui::text::{
    centered_fixed, fit_into, form_label, form_value, popup_block, tail_display_width,
};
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
    let area = fit_into(
        centered_fixed(
            frame.area(),
            66.min(frame.area().width),
            13.min(frame.area().height),
        ),
        body,
    );
    frame.render_widget(Clear, area);
    let block = popup_block(
        " Create Calendar ",
        " Tab field · ←/→ source · Ctrl-S save · Esc cancel ",
        area,
    );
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
        let columns = Layout::horizontal([Constraint::Length(12), Constraint::Min(12)]).split(row);
        let selected = index == form.selected;
        frame.render_widget(form_label(field.label(), selected), columns[0]);
        let value = form.value_of(field, &app.calendar_sources);
        // The source field is a choice, not typed text.
        let value = if selected && field != CalendarFormField::Source {
            tail_display_width(&value, columns[1].width)
        } else {
            value
        };
        frame.render_widget(form_value(value, selected), columns[1]);
    }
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
    let area = fit_into(
        centered_fixed(
            frame.area(),
            64.min(frame.area().width),
            8.min(frame.area().height),
        ),
        body,
    );
    frame.render_widget(Clear, area);
    let (title, label) = match form.attribute {
        CalendarAttribute::Title => (" Rename Calendar ", "Title:"),
        CalendarAttribute::Color => (" Change Calendar Color ", "Color:"),
    };
    let block = popup_block(title, " Ctrl-S save · Esc cancel ", area);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let row = Rect::new(inner.x, inner.y, inner.width, 1);
    let columns = Layout::horizontal([Constraint::Length(12), Constraint::Min(12)]).split(row);
    frame.render_widget(Paragraph::new(label).style(heading_style()), columns[0]);
    frame.render_widget(
        Paragraph::new(tail_display_width(&form.value, columns[1].width)).style(selection_style()),
        columns[1],
    );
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
            .block(popup_block(" Delete Calendar ", "", area)),
        area,
    );
}
