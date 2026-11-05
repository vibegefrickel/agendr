mod forms;

pub(super) use forms::{
    draw_calendar_create_form, draw_calendar_delete_confirm, draw_calendar_edit_form,
};

use super::calendar_colors::{CalendarColors, calendar_color_of};
use super::key_hints::SELECT_HINT;
use super::text::{
    bordered_content_block, centered, detail_line, draw_empty, fit_into, popup_block,
};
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
    widgets::{Clear, List, ListItem, ListState, Paragraph, Wrap},
};

/// Gives the footer hint of the Calendar Manager. It lists only the actions that the selected
/// calendar and the backend allow.
pub(super) fn calendar_manager_help(app: &App) -> String {
    let selected = app.snapshot.calendars.get(app.selected_calendar);
    let can_modify_metadata =
        selected.is_some_and(|calendar| calendar.permissions.can_modify_metadata);
    let can_rename = app.calendar_capabilities.can_update && can_modify_metadata;
    let can_color = app.calendar_capabilities.can_change_color && can_modify_metadata;
    let can_delete = app.calendar_capabilities.can_delete
        && selected.is_some_and(|calendar| calendar.permissions.can_delete);
    let mut help = format!(" {SELECT_HINT}");
    if app.calendar_capabilities.can_create {
        help.push_str("  c create");
    }
    if can_rename {
        help.push_str("  e rename");
    }
    if can_color {
        help.push_str("  C color");
    }
    if can_delete {
        help.push_str("  d delete");
    }
    help.push_str("  Enter details  Esc return ");
    help
}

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

/// Gives the list row of one calendar: the marker, the color, the visibility and the lock.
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
    let area = fit_into(centered(frame.area(), 64, 68), body);
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(calendar_detail_lines(
            app.snapshot.calendars.get(app.selected_calendar),
            app,
        ))
        .wrap(Wrap { trim: true })
        .block(popup_block(
            " Calendar Details ",
            " Enter or Esc return ",
            area,
        )),
        area,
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
        ui::draw,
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
