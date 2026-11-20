use crate::app::{App, EditorMode, EventForm, FormField};
use crate::model::{Attendee, InvitationStatus};
use crate::ui::text::{dialog_share, draw_selected_input, form_label, form_value, input_view};
use crate::ui::theme::palette;
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};
use tuilibr::frame::{
    Rows, TextFieldView, dialog_box, dialog_rect, draw_text_field, text_field_width,
};

mod view;

pub(in crate::ui) use view::form_scroll_limit;

/// The hint of the editable form.
const FORM_HINT: &str = "Tab field · Ctrl-S save · Esc cancel";

/// The columns of the label of a form row.
const LABEL_COLUMNS: u16 = 16;

/// The rows of the Notes box. The Notes wrap in the box and scroll inside it.
const NOTES_ROWS: u16 = 3;

/// One shown row of the form: a field of the field move, or a read-only row that the field
/// move skips.
enum FormRow {
    Field {
        index: usize,
        field: FormField,
    },
    ReadOnly {
        label: &'static str,
        value: Line<'static>,
    },
}

impl FormRow {
    /// Gives the terminal rows of the row, so that the scroll keeps the whole Notes box in view.
    const fn height(&self) -> u16 {
        match self {
            Self::Field {
                field: FormField::Notes,
                ..
            } => NOTES_ROWS,
            _ => 1,
        }
    }
}

/// Draws the event form. A long form scrolls, so that the selected field stays visible. The
/// read-only form scrolls by rows.
pub(in crate::ui) fn draw_form(frame: &mut Frame<'_>, app: &App, form: &EventForm, body: Rect) {
    if form.is_read_only() {
        view::draw_read_only_form(frame, app, form, body);
        return;
    }
    let inner = dialog_box(
        frame,
        body,
        form_title(form),
        form_size(body),
        Some(FORM_HINT),
    );
    let rows = form_rows(form, inner);
    let heights: Vec<u16> = rows.iter().map(FormRow::height).collect();
    let selected_row = rows
        .iter()
        .position(|row| matches!(row, FormRow::Field { index, .. } if *index == form.selected))
        .unwrap_or(0);
    let first = first_visible_row(&heights, selected_row, inner.height);
    let bottom = inner.bottom();
    let mut y = inner.y;
    for (row, height) in rows.into_iter().zip(heights.iter().copied()).skip(first) {
        if y >= bottom {
            break;
        }
        // The last row can show only its top rows.
        let area = Rect::new(inner.x, y, inner.width, height.min(bottom - y));
        y = y.saturating_add(height);
        match row {
            FormRow::Field { index, field } => {
                draw_form_field(frame, app, form, field, index == form.selected, area);
            }
            FormRow::ReadOnly { label, value } => {
                let [label_area, value_area] = field_columns(area);
                // The next attendees leave the label column blank.
                if !label.is_empty() {
                    frame.render_widget(form_label(label, false), label_area);
                }
                frame.render_widget(Paragraph::new(value), value_area);
            }
        }
    }
    let used: u16 = heights.iter().copied().fold(0, u16::saturating_add);
    if inner.height > used {
        frame.render_widget(
            Paragraph::new(format!("Repeat summary: {}", form.recurrence.summary()))
                .style(Style::default().fg(palette().muted)),
            Rect::new(inner.x, inner.y + used, inner.width, 1),
        );
    }
}

/// Gives the shown rows in order. The organizer and the attendees follow the URL, and an empty
/// value shows no row.
fn form_rows(form: &EventForm, inner: Rect) -> Vec<FormRow> {
    let mut rows = Vec::new();
    for (index, field) in form.visible_fields().into_iter().enumerate() {
        rows.push(FormRow::Field { index, field });
        if field == FormField::Url {
            rows.extend(
                people_lines(form, attendee_row_limit(inner))
                    .map(|(label, value)| FormRow::ReadOnly { label, value }),
            );
        }
    }
    rows
}

/// Gives the most attendee rows of the editable form in `inner`. The field move skips these
/// rows, so more than half of the box height without its borders hides rows between the URL and
/// the Alerts.
fn attendee_row_limit(inner: Rect) -> usize {
    usize::from(inner.height.saturating_add(2) / 2).max(1)
}

/// Gives the labels and the values of the organizer and the attendees. The save never writes
/// them. More than `limit` attendees end with a row that counts the rest.
fn people_lines(
    form: &EventForm,
    limit: usize,
) -> impl Iterator<Item = (&'static str, Line<'static>)> + '_ {
    let organizer = form.organizer.iter().map(|organizer| {
        let text = format!("{} {}", organizer.name, organizer.email);
        (
            "Organizer",
            Line::from(Span::styled(text, Style::default().fg(palette().text))),
        )
    });
    let count = form.attendees.len();
    let shown = if count > limit { limit - 1 } else { count };
    let attendees = form.attendees[..shown]
        .iter()
        .map(attendee_line)
        .chain((shown < count).then(|| {
            Line::from(Span::styled(
                format!("… {} more attendees", count - shown),
                Style::default().fg(palette().muted),
            ))
        }))
        .enumerate()
        .map(|(index, line)| (if index == 0 { "Attendees" } else { "" }, line));
    organizer.chain(attendees)
}

/// Shows an attendee with a status marker, the status, the role and the participant type.
fn attendee_line(attendee: &Attendee) -> Line<'static> {
    let marker = match attendee.status {
        InvitationStatus::Accepted => "✓",
        InvitationStatus::Declined => "×",
        InvitationStatus::Tentative => "?",
        InvitationStatus::Pending => "…",
        _ => "•",
    };
    let name = if attendee.name.is_empty() {
        &attendee.email
    } else {
        &attendee.name
    };
    let mut metadata = vec![attendee.status.to_string()];
    if !attendee.role.is_empty() && attendee.role != "unknown" {
        metadata.push(attendee.role.clone());
    }
    if !attendee.participant_type.is_empty() && attendee.participant_type != "unknown" {
        metadata.push(attendee.participant_type.clone());
    }
    if attendee.is_current_user {
        metadata.push("you".into());
    }
    Line::from(vec![
        Span::styled(format!("{marker} "), Style::default().fg(palette().muted)),
        Span::styled(name.to_owned(), Style::default().fg(palette().text)),
        Span::styled(
            format!("  {}", metadata.join(" · ")),
            Style::default().fg(palette().muted),
        ),
    ])
}

/// Gives the columns of the selected text field, so that the viewport sync scrolls it. A row
/// without text gives `None`.
pub(in crate::ui) fn form_input_width(form: &EventForm, body: Rect) -> Option<usize> {
    if form.is_read_only() {
        return None;
    }
    let inner = form_inner(body);
    let [_, value] = field_columns(Rect::new(inner.x, inner.y, inner.width, 1));
    Some(text_field_width(
        value,
        &input_row(form, form.field())?.prefix,
    ))
}

/// Gives the size of the form box as a share of the body, so that the draw and the input width
/// agree.
fn form_size(body: Rect) -> (u16, u16) {
    dialog_share(body, 84, 92)
}

/// Gives the inner rect of the form box without a draw.
fn form_inner(body: Rect) -> Rect {
    dialog_rect(body, form_size(body))
}

/// Gives the title of the form box from the editor mode.
const fn form_title(form: &EventForm) -> &'static str {
    match &form.editor_mode {
        _ if form.is_read_only() => "Event",
        EditorMode::Create => "Create Event",
        EditorMode::Edit { .. } => "Edit Event",
        EditorMode::Duplicate { .. } => "Duplicate Event",
    }
}

/// Splits a form row into the label and the value.
fn field_columns(row: Rect) -> [Rect; 2] {
    Layout::horizontal([Constraint::Length(LABEL_COLUMNS), Constraint::Min(10)]).areas(row)
}

/// Builds the input of `field` if it takes typed text now. The alarm row shows the text around
/// the field of its text step. The Notes wrap in their box of rows.
fn input_row(form: &EventForm, field: FormField) -> Option<TextFieldView<'_>> {
    if field == FormField::Alarms {
        let input = form.alarm_state.text_input()?;
        return Some(TextFieldView {
            suffix: Span::raw(input.suffix),
            ..input_view(Span::raw(input.prefix), input.field, Style::default())
        });
    }
    let text = form.text_field(field)?;
    let rows = if field == FormField::Notes {
        Rows::Wrapped
    } else {
        Rows::One
    };
    Some(TextFieldView {
        rows,
        ..input_view(Span::raw(""), text, Style::default())
    })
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
        draw_selected_input(frame, value, &input);
        return;
    }
    if field == FormField::Notes
        && let Some(input) = input_row(form, field)
    {
        // Without the focus, the box shows the start of the Notes and no cursor. The wrapped
        // draw scrolls to the cursor, so a copy of the field puts its cursor at the start.
        let mut start = input.field.clone();
        start.move_start();
        let view = TextFieldView {
            field: &start,
            style: Style::default().fg(palette().text),
            cursor: false,
            ..input
        };
        draw_text_field(frame, value, &view);
        return;
    }
    frame.render_widget(
        form_value(form.value_of(field, &app.snapshot.calendars), selected),
        value,
    );
}

/// Gives the first shown row, so that the whole selected row stays in `height` terminal rows.
/// `heights` holds the terminal rows of each form row.
fn first_visible_row(heights: &[u16], selected: usize, height: u16) -> usize {
    let mut used: u16 = 0;
    let mut first = selected;
    for (index, row_height) in heights.iter().enumerate().take(selected + 1).rev() {
        used = used.saturating_add(*row_height);
        if used > height {
            break;
        }
        first = index;
    }
    first
}

#[cfg(test)]
mod tests {
    use crate::{app::Zoom, ui::draw};
    use ratatui::{Terminal, backend::TestBackend};

    #[test]
    fn the_form_scrolls_to_keep_the_selected_field_visible() {
        let ones = [1; 20];
        assert_eq!(super::first_visible_row(&ones, 0, 15), 0);
        assert_eq!(super::first_visible_row(&ones, 14, 15), 0);
        assert_eq!(super::first_visible_row(&ones, 15, 15), 1);
        assert_eq!(super::first_visible_row(&ones, 3, 0), 3);
    }

    #[test]
    fn the_form_scroll_counts_the_three_rows_of_the_notes_box() {
        // Rows 0 to 4 take one row each, and row 5 is the Notes box.
        let heights = [1, 1, 1, 1, 1, super::NOTES_ROWS, 1];
        assert_eq!(super::first_visible_row(&heights, 5, 8), 0);
        assert_eq!(super::first_visible_row(&heights, 5, 7), 1);
        assert_eq!(super::first_visible_row(&heights, 6, 5), 4);
        assert_eq!(super::first_visible_row(&heights, 5, 2), 5);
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
            &app.clock,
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
            crate::app::EventForm::duplicate_from(&event, &app.snapshot.calendars, &app.clock);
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
            &app.clock,
        );
        form.selected = 1;
        app.enter_modal(crate::app::Modal::Form(Box::new(form)));
        let mut terminal = Terminal::new(TestBackend::new(80, 30)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = crate::ui::test_support::rendered(&terminal);
        assert!(contents.contains("STARTMARK"), "{contents}");
    }

    /// Gives an attendee with `name`, `email` and `status`.
    fn attendee(
        name: &str,
        email: &str,
        status: crate::model::InvitationStatus,
    ) -> crate::model::Attendee {
        crate::model::Attendee {
            name: name.into(),
            email: email.into(),
            status,
            role: "required".into(),
            participant_type: "person".into(),
            ..crate::model::Attendee::default()
        }
    }

    /// Opens the edit form of the first event with an organizer and two attendees.
    async fn people_form_app() -> crate::app::App {
        use crate::model::InvitationStatus;
        let mut app = crate::ui::test_support::dense_day_app(1, false).await;
        app.zoom = Zoom::Days(1);
        let mut event = app.snapshot.events[0].clone();
        event.url = "https://example.com/meeting".into();
        event.organizer = Some(attendee(
            "Ada",
            "ada@example.com",
            InvitationStatus::Accepted,
        ));
        let mut you = attendee("", "grace@example.com", InvitationStatus::Tentative);
        you.is_current_user = true;
        event.attendees = vec![
            attendee("Linus", "linus@example.com", InvitationStatus::Declined),
            you,
        ];
        let form = crate::app::EventForm::from_event(&event, &app.snapshot.calendars, &app.clock);
        app.enter_modal(crate::app::Modal::Form(Box::new(form)));
        app
    }

    #[tokio::test]
    async fn the_organizer_and_the_attendees_follow_the_url_as_read_only_rows() {
        use crate::ui::{
            test_support::{buffer_rows, find_in_buffer, popup_style_of, render_buffer},
            theme::palette,
        };
        let mut app = people_form_app().await;
        let buffer = render_buffer(&mut app, 120, 40);
        let row_of = |needle: &str| {
            find_in_buffer(&buffer, needle)
                .unwrap_or_else(|| panic!("{needle:?} is not shown"))
                .1
        };
        let url = row_of("URL:");
        let organizer = row_of("Organizer:");
        assert_eq!(row_of("Ada ada@example.com"), organizer);
        assert_eq!(row_of("Attendees:"), organizer + 1);
        assert_eq!(
            row_of("× Linus  declined · required · person"),
            organizer + 1
        );
        // An attendee without a name shows the email.
        assert_eq!(
            row_of("? grace@example.com  maybe · required · person · you"),
            organizer + 2
        );
        assert_eq!(organizer, url + 1);
        assert_eq!(row_of("Alerts:"), organizer + 3);
        let blank_label = buffer_rows(&buffer)[usize::from(organizer + 2)].contains(" :  ");
        assert!(!blank_label, "the second attendee row has no label");
        assert_eq!(
            popup_style_of(&buffer, "Edit Event", "×").0,
            palette().muted
        );
        assert_eq!(
            popup_style_of(&buffer, "Edit Event", "declined").0,
            palette().muted
        );
    }

    #[tokio::test]
    async fn the_field_move_skips_the_read_only_rows() {
        let app = people_form_app().await;
        let mut form = app.event_form().unwrap().clone();
        let url = form
            .visible_fields()
            .iter()
            .position(|field| *field == crate::app::FormField::Url)
            .unwrap();
        form.selected = url;
        form.next_field();
        assert_eq!(form.field(), crate::app::FormField::Alarms);
    }

    #[tokio::test]
    async fn an_event_without_people_shows_no_people_rows() {
        let mut app = crate::ui::test_support::dense_day_app(1, false).await;
        app.zoom = Zoom::Days(1);
        let event = app.snapshot.events[0].clone();
        let form = crate::app::EventForm::from_event(&event, &app.snapshot.calendars, &app.clock);
        app.enter_modal(crate::app::Modal::Form(Box::new(form)));
        let contents = crate::ui::test_support::buffer_rows(
            &crate::ui::test_support::render_buffer(&mut app, 120, 40),
        )
        .join("\n");
        assert!(contents.contains("URL:"), "{contents}");
        assert!(!contents.contains("Organizer"), "{contents}");
        assert!(!contents.contains("Attendees"), "{contents}");
    }

    #[tokio::test]
    async fn a_read_only_form_has_its_own_title_and_no_text_cursor() {
        let mut app = people_form_app().await;
        let area = ratatui::layout::Rect::new(0, 0, 120, 40);
        let form = app.event_form().unwrap().clone();
        assert!(super::form_input_width(&form, area).is_some());
        let mut read_only = form;
        read_only.access = crate::app::FormAccess::ReadOnly { scroll: 0 };
        assert_eq!(super::form_input_width(&read_only, area), None);
        app.close_all_modals();
        app.enter_modal(crate::app::Modal::Form(Box::new(read_only)));
        let contents = crate::ui::test_support::buffer_rows(
            &crate::ui::test_support::render_buffer(&mut app, 120, 40),
        )
        .join("\n");
        assert!(contents.contains(" Event "), "{contents}");
        assert!(!contents.contains(" Edit Event "), "{contents}");
        assert!(contents.contains("Organizer:"), "{contents}");
    }
}
