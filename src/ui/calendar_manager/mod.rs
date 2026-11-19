mod forms;

pub(super) use forms::{
    calendar_form_input_width, draw_calendar_create_form, draw_calendar_delete_confirm,
};

use super::calendar_colors::CalendarColors;
use super::text::{
    detail_line, display_width, draw_empty, draw_selected_input, input_view, truncate_display_width,
};
use super::theme::{active_style, heading_style, palette, permission_color, selection_style};
use crate::{
    app::{App, CalendarDetailsForm, CalendarDetailsRow, Mode},
    layout::{CalendarListLine, CalendarManagerLayout},
    model::CalendarInfo,
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Paragraph, Wrap},
};
use std::borrow::Cow;
use tuilibr::frame::{TextFieldView, dim_pane, pane_box, text_field_width};

/// The columns of a row label in the details pane, as `detail_line` writes them.
const LABEL_COLUMNS: u16 = 14;

/// Draws the calendar list and the details of the selected calendar in the two tuilibr pane
/// boxes. The pane with the focus has the colored box, and the other pane is dimmed.
pub(super) fn draw_calendar_manager(
    frame: &mut Frame<'_>,
    app: &App,
    layout: &CalendarManagerLayout,
) {
    let form = app.calendar_details();
    let details_focused = form.is_some();
    let calendars = calendars_with_chosen_color(&app.snapshot.calendars, form);
    let colors = CalendarColors::new(&calendars);
    pane_box(
        frame.buffer_mut(),
        layout.list_box,
        "Calendars",
        !details_focused,
    );
    pane_box(
        frame.buffer_mut(),
        layout.details_box,
        "Calendar",
        details_focused,
    );
    draw_calendar_list(frame, app, layout, &colors);
    draw_calendar_details(frame, app, form, layout.details, &colors);
    let unfocused = if details_focused {
        layout.list
    } else {
        layout.details
    };
    dim_pane(frame.buffer_mut(), Some(unfocused));
}

/// Gives the calendars with the color that the details pane chose, so that the list and the
/// details show the color before the save.
fn calendars_with_chosen_color<'calendars>(
    calendars: &'calendars [CalendarInfo],
    form: Option<&CalendarDetailsForm>,
) -> Cow<'calendars, [CalendarInfo]> {
    let Some(form) = form.filter(|form| form.color_changed()) else {
        return Cow::Borrowed(calendars);
    };
    Cow::Owned(
        calendars
            .iter()
            .map(|calendar| {
                let mut calendar = calendar.clone();
                if calendar.id == form.calendar_id {
                    calendar.color.clone_from(&form.color);
                }
                calendar
            })
            .collect(),
    )
}

/// Draws the visible rows of the list, or an empty state without calendars.
fn draw_calendar_list(
    frame: &mut Frame<'_>,
    app: &App,
    layout: &CalendarManagerLayout,
    colors: &CalendarColors,
) {
    if app.snapshot.calendars.is_empty() {
        draw_empty(
            frame,
            layout.list,
            "No calendars",
            "Refresh calendar metadata to try again",
        );
        return;
    }
    for (line, row) in layout.visible_lines() {
        let line = match line {
            CalendarListLine::Gap => continue,
            CalendarListLine::Account(index) => app
                .snapshot
                .calendars
                .get(index)
                .map(|calendar| account_heading(&calendar.account)),
            CalendarListLine::Calendar(index) => {
                app.snapshot.calendars.get(index).map(|calendar| {
                    calendar_row(
                        calendar,
                        colors.of(&calendar.id),
                        index == app.selected_calendar,
                        row.width,
                    )
                })
            }
        };
        if let Some(line) = line {
            frame.render_widget(Paragraph::new(line), row);
        }
    }
}

/// Gives the muted heading of an account. A calendar without an account goes under "Other".
fn account_heading(account: &str) -> Line<'static> {
    Line::from(Span::styled(
        if account.is_empty() {
            "Other".to_owned()
        } else {
            account.to_owned()
        },
        Style::default()
            .fg(palette().muted)
            .add_modifier(Modifier::BOLD),
    ))
}

/// Gives the row of one calendar: the marker, the visibility mark, the color dot, the title,
/// the lock and the default mark. The row never wraps, so that one calendar is one row.
fn calendar_row(
    calendar: &CalendarInfo,
    color: Color,
    selected: bool,
    width: u16,
) -> Line<'static> {
    let lock = if calendar.is_writable { "" } else { "  🔒" };
    let default = if calendar.is_default { "  default" } else { "" };
    // The marker, the mark and the dot take 8 columns. The lock takes 4, the default mark 9.
    let fixed = 8 + display_width(lock) + default.len();
    let title_width = usize::from(width).saturating_sub(fixed);
    Line::from(vec![
        Span::styled(
            if selected { "▶ " } else { "  " },
            Style::default().fg(palette().accent),
        ),
        Span::styled(
            if calendar.enabled { "[x] " } else { "[ ] " },
            Style::default().fg(permission_color(calendar.enabled)),
        ),
        Span::styled("● ", Style::default().fg(color)),
        Span::styled(
            truncate_display_width(&calendar.title, title_width),
            Style::default()
                .fg(palette().text)
                .add_modifier(if selected {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        ),
        Span::styled(lock, Style::default().fg(palette().muted)),
        Span::styled(default, Style::default().fg(palette().muted)),
    ])
}

/// Draws the details pane: the Name and the Color row, then the source, the ID, the
/// permissions and the helper capabilities.
fn draw_calendar_details(
    frame: &mut Frame<'_>,
    app: &App,
    form: Option<&CalendarDetailsForm>,
    area: Rect,
    colors: &CalendarColors,
) {
    let Some(calendar) = app.snapshot.calendars.get(app.selected_calendar) else {
        draw_empty(
            frame,
            area,
            "No calendar selected",
            "Calendar details will appear here",
        );
        return;
    };
    let [name_row, color_row, _, rest] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(area);
    // The row selection shows only while the keys go to the details pane.
    let selected_row = form
        .filter(|_| app.mode() == Mode::CalendarDetails)
        .map(|form| form.row);
    draw_name_row(frame, calendar, form, selected_row, name_row);
    let color = colors.of(&calendar.id);
    let color_text = form.map_or_else(|| calendar.color.clone(), CalendarDetailsForm::color_label);
    let selected = selected_row == Some(CalendarDetailsRow::Color);
    let [label, value] = label_columns(color_row);
    frame.render_widget(row_label("Color", selected), label);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled("● ", Style::default().fg(color)),
            Span::styled(color_text, value_style(selected)),
        ])),
        value,
    );
    frame.render_widget(
        Paragraph::new(calendar_detail_lines(calendar, app)).wrap(Wrap { trim: true }),
        rest,
    );
}

/// Draws the Name row. While the row has the focus, it is a text field with the cursor.
fn draw_name_row(
    frame: &mut Frame<'_>,
    calendar: &CalendarInfo,
    form: Option<&CalendarDetailsForm>,
    selected_row: Option<CalendarDetailsRow>,
    row: Rect,
) {
    let selected = selected_row == Some(CalendarDetailsRow::Name);
    let [label, value] = label_columns(row);
    frame.render_widget(row_label("Name", selected), label);
    match form {
        Some(form) if selected => draw_selected_input(frame, value, &name_input(form)),
        Some(form) => frame.render_widget(
            Paragraph::new(form.name.text().to_owned()).style(value_style(false)),
            value,
        ),
        None => frame.render_widget(
            Paragraph::new(calendar.title.clone()).style(value_style(false)),
            value,
        ),
    }
}

/// Gives the columns of the Name text field, so that the viewport sync scrolls it.
pub(super) fn calendar_details_input_width(
    app: &App,
    layout: &CalendarManagerLayout,
) -> Option<usize> {
    let form = app.calendar_details()?;
    let [_, value] = label_columns(layout.details);
    Some(text_field_width(value, &name_input(form).prefix))
}

/// Builds the input row of the Name field. The row style gives the text its color.
fn name_input(form: &CalendarDetailsForm) -> TextFieldView<'_> {
    input_view(Span::raw(""), &form.name, Style::default())
}

/// Splits a row of the details pane into the label and the value.
fn label_columns(row: Rect) -> [Rect; 2] {
    Layout::horizontal([Constraint::Length(LABEL_COLUMNS), Constraint::Min(1)]).areas(row)
}

/// Gives the label of an editable row. The selected row uses the active style.
fn row_label(label: &str, selected: bool) -> Paragraph<'static> {
    Paragraph::new(label.to_owned()).style(if selected {
        active_style()
    } else {
        Style::default().fg(palette().muted)
    })
}

/// Gives the style of an editable value. The selected row takes the selection style.
fn value_style(selected: bool) -> Style {
    if selected {
        selection_style()
    } else {
        Style::default().fg(palette().text)
    }
}

/// Lists the account, the ID, the event permissions and the backend capabilities.
fn calendar_detail_lines(calendar: &CalendarInfo, app: &App) -> Vec<Line<'static>> {
    let mut lines = vec![
        detail_line("Source", &calendar_source(calendar), palette().text),
        detail_line("ID", &calendar.id, palette().muted),
        Line::from(""),
        Line::from(Span::styled("Permissions", heading_style())),
        permission_line("Create events", calendar.permissions.can_create_events),
        permission_line("Modify events", calendar.permissions.can_modify_events),
        permission_line("Metadata", calendar.permissions.can_modify_metadata),
        permission_line("Delete", calendar.permissions.can_delete),
        Line::from(""),
    ];
    lines.extend(backend_capability_lines(app));
    lines
}

/// Gives the "Source" text: the account and the provider.
fn calendar_source(calendar: &CalendarInfo) -> String {
    if calendar.account.is_empty() {
        calendar.provider.clone()
    } else if calendar.provider.is_empty() {
        calendar.account.clone()
    } else {
        format!("{} · {}", calendar.account, calendar.provider)
    }
}

/// Builds a line that shows whether the calendar allows an action.
fn permission_line(label: &str, allowed: bool) -> Line<'static> {
    let text = if allowed { "allowed" } else { "not allowed" };
    detail_line(label, text, permission_color(allowed))
}

/// Lists what the backend supports, under a heading. The result does not depend on the calendar.
fn backend_capability_lines(app: &App) -> Vec<Line<'static>> {
    let capabilities = &app.calendar_capabilities;
    let capability_line = |label: &str, supported: bool| {
        let text = if supported {
            "supported"
        } else {
            "unsupported"
        };
        detail_line(label, text, permission_color(supported))
    };
    vec![
        Line::from(Span::styled("Backend capabilities", heading_style())),
        capability_line("Create", capabilities.can_create),
        capability_line("Rename", capabilities.can_update),
        capability_line("Set color", capabilities.can_change_color),
        capability_line("Delete", capabilities.can_delete),
    ]
}

#[cfg(test)]
mod tests {
    use crate::{
        app::{App, Mode},
        backend::CalendarBackend,
        config::Config,
        model::{AuthorizationStatus, Snapshot},
        ui::{
            draw,
            test_support::{buffer_rows, find_in_buffer, render_buffer, rendered},
        },
    };
    use ratatui::{
        Terminal,
        backend::TestBackend,
        style::{Color, Modifier},
    };

    /// Gives an app with the seeded calendars and every helper capability.
    async fn seeded_app() -> App {
        let backend = crate::backend::MockBackend::seeded();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars: backend.calendars().await.unwrap(),
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: None,
            },
        );
        app.calendar_capabilities.can_create = true;
        app.calendar_capabilities.can_update = true;
        app.calendar_capabilities.can_change_color = true;
        app.calendar_capabilities.can_delete = true;
        app
    }

    /// Gives an app with thirty calendars, the last one selected.
    async fn app_with_many_calendars() -> App {
        let mut app = seeded_app().await;
        let template = app.snapshot.calendars[0].clone();
        app.snapshot.calendars = (0..30)
            .map(|index| {
                let mut calendar = template.clone();
                calendar.id = format!("many-{index}");
                calendar.title = format!("Zone {index:02}");
                calendar
            })
            .collect();
        app.selected_calendar = 29;
        app
    }

    #[tokio::test]
    async fn calendar_manager_renders_mixed_permission_metadata() {
        let mut app = seeded_app().await;
        app.open_calendar_manager();
        app.selected_calendar = app
            .snapshot
            .calendars
            .iter()
            .position(|calendar| calendar.id == "shared")
            .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(contents.contains("Shared Calendar"), "{contents}");
        assert!(contents.contains("not allowed"), "{contents}");
        assert!(contents.contains("Backend capabilities"), "{contents}");
    }

    #[test]
    fn the_calendar_manager_without_calendars_shows_both_empty_states() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.open_calendar_manager();
        // The list takes three tenths of the width, so the hint fits on one row at 200 columns.
        let mut terminal = Terminal::new(TestBackend::new(200, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(contents.contains("No calendars"), "{contents}");
        assert!(
            contents.contains("Refresh calendar metadata to try again"),
            "{contents}"
        );
        assert!(contents.contains("No calendar selected"), "{contents}");
        assert!(
            contents.contains("Calendar details will appear here"),
            "{contents}"
        );
    }

    #[tokio::test]
    async fn a_narrow_terminal_puts_the_calendar_list_above_the_details() {
        let mut app = seeded_app().await;
        app.open_calendar_manager();
        let buffer = render_buffer(&mut app, 50, 40);
        let list = find_in_buffer(&buffer, "─ Calendars ").unwrap();
        let details = find_in_buffer(&buffer, "─ Calendar ").unwrap();
        assert_eq!(list.0, details.0, "the panes start in the same column");
        assert!(details.1 > list.1, "the details pane is below the list");

        let buffer = render_buffer(&mut app, 120, 40);
        let list = find_in_buffer(&buffer, "─ Calendars ").unwrap();
        let details = find_in_buffer(&buffer, "─ Calendar ").unwrap();
        assert_eq!(
            list.1, details.1,
            "a wide terminal shows the panes side by side"
        );
    }

    #[tokio::test]
    async fn the_pane_with_the_focus_has_the_colored_box_and_the_other_pane_is_dim() {
        let mut app = seeded_app().await;
        app.open_calendar_manager();
        let buffer = render_buffer(&mut app, 120, 40);
        let list = find_in_buffer(&buffer, "─ Calendars ").unwrap();
        let details = find_in_buffer(&buffer, "─ Calendar ").unwrap();
        // tuilibr colors the box with the focus and draws the other box dark gray.
        assert_eq!(buffer[list].fg, tuilibr::frame::accent());
        assert_eq!(buffer[details].fg, Color::DarkGray);
        let marker = find_in_buffer(&buffer, "▶").unwrap();
        assert_eq!(buffer[marker].fg, tuilibr::frame::accent());
        let id = find_in_buffer(&buffer, "work").unwrap();
        assert!(buffer[id].modifier.contains(Modifier::DIM));

        app.focus_calendar_details();
        assert_eq!(app.mode(), Mode::CalendarDetails);
        let buffer = render_buffer(&mut app, 120, 40);
        assert_eq!(buffer[list].fg, Color::DarkGray);
        assert_eq!(buffer[details].fg, tuilibr::frame::accent());
        let row = find_in_buffer(&buffer, "Personal").unwrap();
        assert!(buffer[row].modifier.contains(Modifier::DIM));
    }

    #[test]
    fn the_selected_detail_row_takes_the_accent_for_its_label_and_its_value() {
        use super::{row_label, value_style};
        use ratatui::{layout::Rect, widgets::Paragraph};
        let render = |paragraph: Paragraph<'static>| {
            let mut buffer = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 8, 1));
            ratatui::widgets::Widget::render(paragraph, buffer.area, &mut buffer);
            buffer[(0, 0)].style()
        };
        let label = render(row_label("Name", true));
        assert_eq!(label.fg, Some(tuilibr::frame::accent()));
        assert!(label.add_modifier.contains(Modifier::BOLD));
        let value = render(Paragraph::new("v").style(value_style(true)));
        assert_eq!(value.bg, Some(tuilibr::frame::accent()));
        assert_eq!(value.fg, Some(Color::Black));
    }

    #[tokio::test]
    async fn the_list_keeps_the_selected_calendar_visible() {
        let mut app = app_with_many_calendars().await;
        app.open_calendar_manager();
        let contents = buffer_rows(&render_buffer(&mut app, 100, 24)).join("\n");
        assert!(contents.contains("▶ [x] ● Zone 29"), "{contents}");
    }

    #[tokio::test]
    async fn a_long_title_stays_on_one_row() {
        let mut app = app_with_many_calendars().await;
        for calendar in &mut app.snapshot.calendars {
            calendar.title = format!("A very long calendar title {}", calendar.title);
        }
        app.open_calendar_manager();
        let rows = buffer_rows(&render_buffer(&mut app, 100, 24));
        let selected = rows
            .iter()
            .find(|row| row.contains("▶ [x] ● A very long"))
            .unwrap();
        // The list box ends at column 36, after one column of padding. The title stops before
        // the default mark with an ellipsis.
        let list: String = selected.chars().take(36).collect();
        assert!(list.ends_with("ca…  default │"), "{list}");
    }

    #[tokio::test]
    async fn the_details_pane_shows_the_changed_name_and_the_chosen_color() {
        let mut app = seeded_app().await;
        app.open_calendar_manager();
        app.focus_calendar_details();
        for code in [
            crossterm::event::KeyCode::Char('!'),
            crossterm::event::KeyCode::Down,
            crossterm::event::KeyCode::Right,
        ] {
            app.handle_key(crossterm::event::KeyEvent::from(code));
        }
        let buffer = render_buffer(&mut app, 120, 40);
        assert!(find_in_buffer(&buffer, "Name          Work!").is_some());
        assert!(find_in_buffer(&buffer, "Red  #CC2222").is_some());
        // The list shows the chosen color before the save.
        let calendars =
            super::calendars_with_chosen_color(&app.snapshot.calendars, app.calendar_details());
        assert_eq!(calendars[0].color, "#CC2222");
        assert_eq!(app.snapshot.calendars[0].color, "#4C8DFF");
    }

    #[tokio::test]
    async fn the_source_is_the_provider_or_the_account_alone_when_the_other_is_empty() {
        let backend = crate::backend::MockBackend::seeded();
        let mut calendar = backend
            .calendars()
            .await
            .unwrap()
            .into_iter()
            .find(|calendar| calendar.id == "work")
            .unwrap();
        calendar.account = String::new();
        assert_eq!(super::calendar_source(&calendar), "CalDAV");
        calendar.account = "Google Workspace".into();
        calendar.provider = String::new();
        assert_eq!(super::calendar_source(&calendar), "Google Workspace");
    }

    #[tokio::test]
    async fn the_details_show_the_account_and_the_provider_as_source() {
        let app = seeded_app().await;
        let work = &app.snapshot.calendars[0];
        let source_line = super::calendar_detail_lines(work, &app)
            .into_iter()
            .map(|line| line.to_string())
            .find(|line| line.starts_with("Source"))
            .unwrap();
        assert_eq!(
            source_line.trim_end(),
            "Source        Google Workspace · CalDAV"
        );
    }
}
