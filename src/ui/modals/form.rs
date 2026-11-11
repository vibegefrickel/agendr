use crate::app::{App, EditorMode, EventForm, FormField};
use crate::ui::text::{
    centered, fit_into, form_label, form_value, popup_block, popup_padding, tail_display_width,
};
use crate::ui::theme::palette;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Style,
    widgets::{Clear, Paragraph},
};

/// Draws the event form. A long form scrolls, so that the selected field stays visible.
pub(in crate::ui) fn draw_form(frame: &mut Frame<'_>, app: &App, form: &EventForm, body: Rect) {
    let area = fit_into(centered(frame.area(), 84, 92), body);
    frame.render_widget(Clear, area);
    let title = match &form.editor_mode {
        EditorMode::Create => " Create Event ",
        EditorMode::Edit { .. } => " Edit Event ",
        EditorMode::Duplicate { .. } => " Duplicate Event ",
    };
    let visible_fields = form.visible_fields();
    let field_rows = u16::try_from(visible_fields.len()).unwrap_or(u16::MAX);
    // The content rows are the fields and the repeat summary below them.
    let inner_block =
        popup_block(title).padding(popup_padding(area.height, field_rows.saturating_add(1)));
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

/// Draws the label and the value of one field. A selected text field shows the end of its value.
fn draw_form_field(
    frame: &mut Frame<'_>,
    app: &App,
    form: &EventForm,
    field: FormField,
    selected: bool,
    row: Rect,
) {
    let columns = Layout::horizontal([Constraint::Length(16), Constraint::Min(10)]).split(row);
    frame.render_widget(form_label(field.label(), selected), columns[0]);
    let value = form.value_of(field, &app.snapshot.calendars);
    // Only the fields that take typed text follow the end of the value.
    let typed = matches!(
        field,
        FormField::Title | FormField::Location | FormField::Notes | FormField::Url
    );
    let value = if selected && typed {
        tail_display_width(&value, columns[1].width)
    } else {
        value
    };
    frame.render_widget(form_value(value, selected), columns[1]);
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
        form.title = format!("{}ENDMARK", "x".repeat(100));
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
