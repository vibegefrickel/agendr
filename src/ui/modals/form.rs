use crate::app::{App, EditorMode, EventForm, FormField};
use crate::ui::text::{
    InputRow, centered, fit_into, form_label, form_value, popup_block, popup_padding,
};
use crate::ui::theme::{palette, selection_style};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::Span,
    widgets::{Block, Clear, Paragraph},
};

/// Draws the event form. A long form scrolls, so that the selected field stays visible.
pub(in crate::ui) fn draw_form(frame: &mut Frame<'_>, app: &App, form: &EventForm, body: Rect) {
    let area = form_area(frame.area(), body);
    frame.render_widget(Clear, area);
    let visible_fields = form.visible_fields();
    let field_rows = u16::try_from(visible_fields.len()).unwrap_or(u16::MAX);
    let inner_block = form_block(form, area, field_rows);
    let inner = inner_block.inner(area);
    frame.render_widget(inner_block, area);
    let available = inner.height.min(field_rows);
    let first = first_visible_row(form.selected, usize::from(available));
    for (row_offset, (index, field)) in visible_fields
        .iter()
        .copied()
        .enumerate()
        .skip(first)
        .take(usize::from(available))
        .enumerate()
    {
        let row = Rect::new(
            inner.x,
            inner
                .y
                .saturating_add(u16::try_from(row_offset).unwrap_or(u16::MAX)),
            inner.width,
            1,
        );
        draw_form_field(frame, app, form, field, index == form.selected, row);
    }
    if inner.height > available {
        frame.render_widget(
            Paragraph::new(format!("Repeat summary: {}", form.recurrence.summary()))
                .style(Style::default().fg(palette().muted)),
            Rect::new(inner.x, inner.y + available, inner.width, 1),
        );
    }
}

/// Gives the columns of the selected text field, so that the viewport sync scrolls it. A row
/// without text gives `None`.
pub(in crate::ui) fn form_input_width(
    form: &EventForm,
    frame_area: Rect,
    body: Rect,
) -> Option<usize> {
    let area = form_area(frame_area, body);
    let field_rows = u16::try_from(form.visible_fields().len()).unwrap_or(u16::MAX);
    let inner = form_block(form, area, field_rows).inner(area);
    let [_, value] = field_columns(Rect::new(inner.x, inner.y, inner.width, 1));
    Some(input_row(form, form.field())?.field_width(value.width))
}

/// The one rect of the form, so that the draw and the input width agree.
fn form_area(frame_area: Rect, body: Rect) -> Rect {
    fit_into(centered(frame_area, 84, 92), body)
}

/// Gives the frame of the form. The content rows are the fields and the repeat summary.
fn form_block(form: &EventForm, area: Rect, field_rows: u16) -> Block<'static> {
    let title = match &form.editor_mode {
        EditorMode::Create => " Create Event ",
        EditorMode::Edit { .. } => " Edit Event ",
        EditorMode::Duplicate { .. } => " Duplicate Event ",
    };
    popup_block(title).padding(popup_padding(area.height, field_rows.saturating_add(1)))
}

/// Splits a form row into the label and the value.
fn field_columns(row: Rect) -> [Rect; 2] {
    Layout::horizontal([Constraint::Length(16), Constraint::Min(10)]).areas(row)
}

/// Builds the input row of `field` if it takes typed text now. The alarm row shows the text
/// around the field of its text step.
fn input_row(form: &EventForm, field: FormField) -> Option<InputRow<'_>> {
    if field == FormField::Alarms {
        let input = form.alarm_state.text_input()?;
        return Some(
            InputRow::new(Span::raw(input.prefix), input.field, Style::default())
                .with_suffix(Span::raw(input.suffix)),
        );
    }
    let text = form.text_field(field)?;
    Some(InputRow::new(Span::raw(""), text, Style::default()))
}

/// Draws the label and the value of one field. A selected text field shows its cursor.
fn draw_form_field(
    frame: &mut Frame<'_>,
    app: &App,
    form: &EventForm,
    field: FormField,
    selected: bool,
    row: Rect,
) {
    let [label, value] = field_columns(row);
    frame.render_widget(form_label(field.label(), selected), label);
    if selected && let Some(input) = input_row(form, field) {
        input.draw(frame, value, selection_style());
        return;
    }
    frame.render_widget(
        form_value(form.value_of(field, &app.snapshot.calendars), selected),
        value,
    );
}

/// Gives the first shown row of a list, so that the selected row stays in the `rows` shown.
fn first_visible_row(selected: usize, rows: usize) -> usize {
    selected.saturating_sub(rows.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use crate::{app::Zoom, ui::draw};
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn the_form_scrolls_to_keep_the_selected_field_visible() {
        assert_eq!(super::first_visible_row(0, 15), 0);
        assert_eq!(super::first_visible_row(14, 15), 0);
        assert_eq!(super::first_visible_row(15, 15), 1);
        assert_eq!(super::first_visible_row(3, 0), 3);
    }

    #[tokio::test]
    async fn a_long_form_value_keeps_its_end_visible_at_80_columns() {
        let mut app = crate::ui::test_support::dense_day_app(1, false).await;
        app.zoom = Zoom::Days(1);
        let mut form = crate::app::EventForm::new(
            0,
            &app.snapshot.calendars,
            app.active_date,
            9 * 60,
            60,
            app.clock,
        );
        form.title = format!("{}ENDMARK", "x".repeat(100)).into();
        form.selected = 0;
        app.enter_modal(crate::app::Modal::Form(Box::new(form)));
        let mut terminal = Terminal::new(TestBackend::new(80, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = crate::ui::test_support::rendered(&terminal);
        assert!(contents.contains("ENDMARK"), "{contents}");
    }

    #[tokio::test]
    async fn a_duplicate_form_has_its_own_title() {
        let mut app = crate::ui::test_support::dense_day_app(1, false).await;
        app.zoom = Zoom::Days(1);
        let event = app.snapshot.events[0].clone();
        let form =
            crate::app::EventForm::duplicate_from(&event, &app.snapshot.calendars, app.clock);
        app.enter_modal(crate::app::Modal::Form(Box::new(form)));
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = crate::ui::test_support::rendered(&terminal);
        assert!(contents.contains(" Duplicate Event "), "{contents}");
        assert!(!contents.contains(" Edit Event "), "{contents}");
    }

    #[tokio::test]
    async fn a_choice_field_keeps_the_start_of_its_text() {
        let mut app = crate::ui::test_support::dense_day_app(1, false).await;
        app.zoom = Zoom::Days(1);
        app.snapshot.calendars[0].title = format!("STARTMARK{}", "y".repeat(100));
        let mut form = crate::app::EventForm::new(
            0,
            &app.snapshot.calendars,
            app.active_date,
            9 * 60,
            60,
            app.clock,
        );
        form.selected = 1;
        app.enter_modal(crate::app::Modal::Form(Box::new(form)));
        let mut terminal = Terminal::new(TestBackend::new(80, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = crate::ui::test_support::rendered(&terminal);
        assert!(contents.contains("STARTMARK"), "{contents}");
    }
}
