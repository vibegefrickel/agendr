use crate::app::{App, EditorMode, EventForm, FormField};
use crate::model::{Attendee, InvitationStatus};
use crate::ui::text::{
    InputRow, centered, fit_into, form_label, form_value, popup_block, popup_padding,
};
use crate::ui::theme::{palette, selection_style};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph},
};

mod view;

pub(in crate::ui) use view::form_scroll_limit;

/// The columns of the label of a form row.
const LABEL_COLUMNS: u16 = 16;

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

/// Draws the event form. A long form scrolls, so that the selected field stays visible. The
/// read-only form scrolls by rows.
pub(in crate::ui) fn draw_form(frame: &mut Frame<'_>, app: &App, form: &EventForm, body: Rect) {
    if form.is_read_only() {
        view::draw_read_only_form(frame, app, form, body);
        return;
    }
    let area = form_area(frame.area(), body);
    frame.render_widget(Clear, area);
    let rows = form_rows(form, area);
    let row_count = u16::try_from(rows.len()).unwrap_or(u16::MAX);
    let inner_block = form_block(form, area, row_count.saturating_add(1));
    let inner = inner_block.inner(area);
    frame.render_widget(inner_block, area);
    let available = inner.height.min(row_count);
    let selected_row = rows
        .iter()
        .position(|row| matches!(row, FormRow::Field { index, .. } if *index == form.selected))
        .unwrap_or(0);
    let first = first_visible_row(selected_row, usize::from(available));
    for (row_offset, row) in rows
        .into_iter()
        .skip(first)
        .take(usize::from(available))
        .enumerate()
    {
        let area = Rect::new(
            inner.x,
            inner
                .y
                .saturating_add(u16::try_from(row_offset).unwrap_or(u16::MAX)),
            inner.width,
            1,
        );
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
    if inner.height > available {
        frame.render_widget(
            Paragraph::new(format!("Repeat summary: {}", form.recurrence.summary()))
                .style(Style::default().fg(palette().muted)),
            Rect::new(inner.x, inner.y + available, inner.width, 1),
        );
    }
}

/// Gives the shown rows in order. The organizer and the attendees follow the URL, and an empty
/// value shows no row.
fn form_rows(form: &EventForm, area: Rect) -> Vec<FormRow> {
    let mut rows = Vec::new();
    for (index, field) in form.visible_fields().into_iter().enumerate() {
        rows.push(FormRow::Field { index, field });
        if field == FormField::Url {
            rows.extend(
                people_lines(form, attendee_row_limit(area))
                    .map(|(label, value)| FormRow::ReadOnly { label, value }),
            );
        }
    }
    rows
}

/// Gives the most attendee rows of the editable form in `area`. The field move skips these
/// rows, so more than half of the popup height hides rows between the URL and the Alerts.
fn attendee_row_limit(area: Rect) -> usize {
    usize::from(area.height.saturating_sub(2) / 2).max(1)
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
        Span::styled(format!("{marker} "), Style::default().fg(palette().accent)),
        Span::styled(name.to_owned(), Style::default().fg(palette().text)),
        Span::styled(
            format!("  {}", metadata.join(" · ")),
            Style::default().fg(palette().muted),
        ),
    ])
}

/// Gives the columns of the selected text field, so that the viewport sync scrolls it. A row
/// without text gives `None`.
pub(in crate::ui) fn form_input_width(
    form: &EventForm,
    frame_area: Rect,
    body: Rect,
) -> Option<usize> {
    if form.is_read_only() {
        return None;
    }
    let area = form_area(frame_area, body);
    let row_count = u16::try_from(form_rows(form, area).len()).unwrap_or(u16::MAX);
    let inner = form_block(form, area, row_count.saturating_add(1)).inner(area);
    let [_, value] = field_columns(Rect::new(inner.x, inner.y, inner.width, 1));
    Some(input_row(form, form.field())?.field_width(value.width))
}

/// The one rect of the form, so that the draw and the input width agree.
fn form_area(frame_area: Rect, body: Rect) -> Rect {
    fit_into(centered(frame_area, 84, 92), body)
}

/// Gives the frame of the form around `content_rows`. A form that fits gets a blank row above
/// and below.
fn form_block(form: &EventForm, area: Rect, content_rows: u16) -> Block<'static> {
    let title = match &form.editor_mode {
        _ if form.is_read_only() => " Event ",
        EditorMode::Create => " Create Event ",
        EditorMode::Edit { .. } => " Edit Event ",
        EditorMode::Duplicate { .. } => " Duplicate Event ",
    };
    popup_block(title).padding(popup_padding(area.height, content_rows))
}

/// Splits a form row into the label and the value.
fn field_columns(row: Rect) -> [Rect; 2] {
    Layout::horizontal([Constraint::Length(LABEL_COLUMNS), Constraint::Min(10)]).areas(row)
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
        let form = crate::app::EventForm::from_event(&event, &app.snapshot.calendars, app.clock);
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
            popup_style_of(&buffer, " Edit Event ", "×").0,
            palette().accent
        );
        assert_eq!(
            popup_style_of(&buffer, " Edit Event ", "declined").0,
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
        let form = crate::app::EventForm::from_event(&event, &app.snapshot.calendars, app.clock);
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
        assert!(super::form_input_width(&form, area, area).is_some());
        let mut read_only = form;
        read_only.access = crate::app::FormAccess::ReadOnly { scroll: 0 };
        assert_eq!(super::form_input_width(&read_only, area, area), None);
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
