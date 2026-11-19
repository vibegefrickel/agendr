mod forms;

pub(super) use forms::{
    calendar_form_input_width, draw_calendar_create_form, draw_calendar_delete_confirm,
    draw_calendar_edit_form,
};

use super::calendar_colors::{CalendarColors, calendar_color_of};
use super::text::{bordered_content_block, detail_line, dialog_share, draw_empty};
use super::theme::{emphasis_style, heading_style, palette, permission_color};
use crate::{
    app::{App, Mode},
    model::CalendarInfo,
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph, Wrap},
};
use tuilibr::frame::dialog_box;

/// Draws the calendar list and the metadata of the selected calendar side by side.
pub(super) fn draw_calendar_manager(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let panes = if area.width >= 72 {
        Layout::horizontal([Constraint::Percentage(43), Constraint::Percentage(57)]).split(area)
    } else {
        Layout::vertical([Constraint::Percentage(48), Constraint::Percentage(52)]).split(area)
    };
    let list_block = bordered_content_block(Line::from(Span::styled(
        " Calendar Manager ",
        heading_style(),
    )));
    let list_area = list_block.inner(panes[0]);
    frame.render_widget(list_block, panes[0]);
    draw_calendar_manager_list(frame, app, list_area);

    let details_block = bordered_content_block(Line::from(Span::styled(
        " Selected Calendar ",
        heading_style(),
    )));
    let details_area = details_block.inner(panes[1]);
    frame.render_widget(details_block, panes[1]);
    draw_calendar_manager_metadata(frame, app, details_area);
}

/// Draws the list pane of the Calendar Manager, or an empty state without calendars.
fn draw_calendar_manager_list(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let focused = app.mode() == Mode::CalendarManager;
    let colors = CalendarColors::new(&app.snapshot.calendars);
    let items = app
        .snapshot
        .calendars
        .iter()
        .enumerate()
        .map(|(index, calendar)| {
            calendar_manager_item(
                calendar,
                colors.of(&calendar.id),
                index == app.selected_calendar,
                focused,
            )
        })
        .collect::<Vec<_>>();
    if items.is_empty() {
        draw_empty(
            frame,
            area,
            "No calendars",
            "Refresh calendar metadata to try again",
        );
    } else {
        // The state scrolls the list, so that the selected row stays visible.
        let mut state = ListState::default().with_selected(Some(app.selected_calendar));
        frame.render_stateful_widget(List::new(items), area, &mut state);
    }
}

/// Gives the list row of one calendar: the marker, the color, the visibility, the lock and the
/// default mark.
fn calendar_manager_item(
    calendar: &CalendarInfo,
    color: Color,
    selected: bool,
    focused: bool,
) -> ListItem<'static> {
    let visibility = if calendar.enabled { "☑" } else { "☐" };
    let readonly = if calendar.is_writable { "" } else { "  🔒" };
    ListItem::new(Line::from(vec![
        Span::styled(
            if selected { "▶ " } else { "  " },
            Style::default().fg(if focused {
                palette().accent
            } else {
                palette().muted
            }),
        ),
        Span::styled("● ", Style::default().fg(color)),
        Span::styled(
            format!("{visibility} {}{readonly}", calendar.title),
            Style::default()
                .fg(palette().text)
                .add_modifier(if selected {
                    Modifier::BOLD
                } else {
                    Modifier::empty()
                }),
        ),
        Span::styled(
            if calendar.is_default { "  default" } else { "" },
            Style::default().fg(palette().muted),
        ),
    ]))
}

/// Draws the metadata pane of the selected calendar.
fn draw_calendar_manager_metadata(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let Some(calendar) = app.snapshot.calendars.get(app.selected_calendar) else {
        draw_empty(
            frame,
            area,
            "No calendar selected",
            "Calendar details will appear here",
        );
        return;
    };
    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                "● ",
                Style::default().fg(calendar_color_of(&app.snapshot.calendars, &calendar.id)),
            ),
            Span::styled(calendar.title.clone(), emphasis_style()),
        ]),
        Line::from(""),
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
    lines.extend([
        Line::from(""),
        Line::from(Span::styled(
            "The footer shows the actions for this calendar.",
            Style::default().fg(palette().muted),
        )),
    ]);
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), area);
}

/// Draws the metadata of the selected calendar as a popup.
pub(super) fn draw_calendar_manager_details(frame: &mut Frame<'_>, app: &App, body: Rect) {
    let inner = dialog_box(
        frame,
        body,
        "Calendar Details",
        dialog_share(body, 64, 68),
        Some("Esc close"),
    );
    frame.render_widget(
        Paragraph::new(calendar_detail_lines(
            app.snapshot.calendars.get(app.selected_calendar),
            app,
        ))
        .wrap(Wrap { trim: true }),
        inner,
    );
}

/// Lists the title, the account, the event permissions and the backend capabilities.
fn calendar_detail_lines(calendar: Option<&CalendarInfo>, app: &App) -> Vec<Line<'static>> {
    let Some(calendar) = calendar else {
        return vec![Line::from("Calendar was removed during refresh.")];
    };
    let mut lines = vec![
        Line::from(Span::styled(calendar.title.clone(), emphasis_style())),
        Line::from(""),
        detail_line("Source", &calendar_source(calendar), palette().text),
        detail_line("ID", &calendar.id, palette().muted),
        permission_line("Event changes", calendar.permissions.can_modify_events),
        permission_line("Metadata", calendar.permissions.can_modify_metadata),
        permission_line("Delete", calendar.permissions.can_delete),
        Line::from(""),
    ];
    lines.extend(backend_capability_lines(app));
    lines
}

/// Gives the "Source" text, so that the metadata pane and the details popup agree.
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
        app::App,
        backend::CalendarBackend,
        config::Config,
        model::{AuthorizationStatus, Snapshot},
        ui::{
            draw,
            test_support::{find_in_buffer, rendered},
        },
    };
    use ratatui::{Terminal, backend::TestBackend};

    #[tokio::test]
    async fn calendar_manager_renders_mixed_permission_metadata() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: None,
            },
        );
        app.open_calendar_manager();
        app.selected_calendar = app
            .snapshot
            .calendars
            .iter()
            .position(|calendar| calendar.id == "shared")
            .unwrap();
        app.calendar_capabilities.can_create = true;
        app.calendar_capabilities.can_update = true;
        app.calendar_capabilities.can_change_color = true;
        app.calendar_capabilities.can_delete = true;

        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect::<String>();
        assert!(rendered.contains("Shared Calendar"));
        assert!(rendered.contains("not allowed"));
        assert!(rendered.contains("Backend capabilities"));
    }

    #[test]
    fn the_calendar_manager_without_calendars_shows_both_empty_states() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.open_calendar_manager();
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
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
    async fn a_narrow_terminal_stacks_the_calendar_list_above_the_metadata() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events: vec![],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: None,
            },
        );
        app.open_calendar_manager();
        let mut terminal = Terminal::new(TestBackend::new(70, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let buffer = terminal.backend().buffer();
        let list = find_in_buffer(buffer, " Calendar Manager ").unwrap();
        let details = find_in_buffer(buffer, " Selected Calendar ").unwrap();
        assert_eq!(list.0, details.0, "the panes start in the same column");
        assert!(details.1 > list.1, "the details pane is below the list");

        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let buffer = terminal.backend().buffer();
        let list = find_in_buffer(buffer, " Calendar Manager ").unwrap();
        let details = find_in_buffer(buffer, " Selected Calendar ").unwrap();
        assert_eq!(
            list.1, details.1,
            "a wide terminal shows the panes side by side"
        );
    }

    #[test]
    fn the_details_popup_names_a_calendar_that_a_refresh_removed() {
        let app = App::new(Config::default(), Snapshot::default());
        let lines = super::calendar_detail_lines(None, &app);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].to_string(), "Calendar was removed during refresh.");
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
    async fn calendar_details_popup_shows_the_account_and_the_provider_as_source() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let app = App::new(Config::default(), Snapshot::default());
        let work = calendars
            .iter()
            .find(|calendar| calendar.id == "work")
            .unwrap();
        let source_line = super::calendar_detail_lines(Some(work), &app)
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
