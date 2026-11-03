use super::key_hints::SELECT_HINT;
use super::text::{
    bordered_content_block, centered, centered_fixed, detail_line, draw_empty, fit_into,
    popup_block, tail_display_width,
};
use super::theme::{calendar_color, palette, permission_color, selection_style};
use crate::{
    app::{
        App, CalendarAttribute, CalendarDeleteConfirmation, CalendarForm, CalendarFormField,
        CalendarTextForm, Mode, MutationState,
    },
    model::CalendarInfo,
};
use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Clear, List, ListItem, ListState, Paragraph, Wrap},
};

pub(super) fn calendar_manager_help(app: &App) -> String {
    let can_rename = app.calendar_capabilities.can_update
        && app
            .snapshot
            .calendars
            .get(app.selected_calendar)
            .is_some_and(|calendar| calendar.permissions.can_modify_metadata);
    let can_color = app.calendar_capabilities.can_change_color
        && app
            .snapshot
            .calendars
            .get(app.selected_calendar)
            .is_some_and(|calendar| calendar.permissions.can_modify_metadata);
    let can_delete = app.calendar_capabilities.can_delete
        && app
            .snapshot
            .calendars
            .get(app.selected_calendar)
            .is_some_and(|calendar| calendar.permissions.can_delete);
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

pub(super) fn draw_calendar_manager(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let panes = if area.width >= 72 {
        Layout::horizontal([Constraint::Percentage(43), Constraint::Percentage(57)]).split(area)
    } else {
        Layout::vertical([Constraint::Percentage(48), Constraint::Percentage(52)]).split(area)
    };
    let list_block = bordered_content_block(Line::from(Span::styled(
        " Calendar Manager ",
        Style::default()
            .fg(palette().accent)
            .add_modifier(Modifier::BOLD),
    )));
    let list_area = list_block.inner(panes[0]);
    frame.render_widget(list_block, panes[0]);
    let focused = app.mode() == Mode::CalendarManager;
    let items = app
        .snapshot
        .calendars
        .iter()
        .enumerate()
        .map(|(index, calendar)| {
            let selected = index == app.selected_calendar;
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
                Span::styled(
                    "● ",
                    Style::default().fg(calendar_color(Some(&calendar.color))),
                ),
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
        })
        .collect::<Vec<_>>();
    if items.is_empty() {
        draw_empty(
            frame,
            list_area,
            "No calendars",
            "Refresh calendar metadata to try again",
        );
    } else {
        // The state scrolls the list, so that the selected row stays visible.
        let mut state = ListState::default().with_selected(Some(app.selected_calendar));
        frame.render_stateful_widget(List::new(items), list_area, &mut state);
    }

    let details_block = bordered_content_block(Line::from(Span::styled(
        " Selected Calendar ",
        Style::default()
            .fg(palette().accent)
            .add_modifier(Modifier::BOLD),
    )));
    let details_area = details_block.inner(panes[1]);
    frame.render_widget(details_block, panes[1]);
    draw_calendar_manager_metadata(frame, app, details_area);
}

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
    let source = if calendar.account.is_empty() {
        calendar.provider.clone()
    } else if calendar.provider.is_empty() {
        calendar.account.clone()
    } else {
        format!("{} · {}", calendar.account, calendar.provider)
    };
    let permission = |allowed: bool| if allowed { "allowed" } else { "not allowed" };
    let lines = vec![
        Line::from(vec![
            Span::styled(
                "● ",
                Style::default().fg(calendar_color(Some(&calendar.color))),
            ),
            Span::styled(
                calendar.title.clone(),
                Style::default()
                    .fg(palette().text)
                    .add_modifier(Modifier::BOLD),
            ),
        ]),
        Line::from(""),
        detail_line("Source", &source, palette().text),
        detail_line("ID", &calendar.id, palette().muted),
        Line::from(""),
        Line::from(Span::styled(
            "Permissions",
            Style::default()
                .fg(palette().accent)
                .add_modifier(Modifier::BOLD),
        )),
        detail_line(
            "Create events",
            permission(calendar.permissions.can_create_events),
            permission_color(calendar.permissions.can_create_events),
        ),
        detail_line(
            "Modify events",
            permission(calendar.permissions.can_modify_events),
            permission_color(calendar.permissions.can_modify_events),
        ),
        detail_line(
            "Metadata",
            permission(calendar.permissions.can_modify_metadata),
            permission_color(calendar.permissions.can_modify_metadata),
        ),
        detail_line(
            "Delete",
            permission(calendar.permissions.can_delete),
            permission_color(calendar.permissions.can_delete),
        ),
        Line::from(""),
        Line::from(Span::styled(
            "Backend capabilities",
            Style::default()
                .fg(palette().accent)
                .add_modifier(Modifier::BOLD),
        )),
        detail_line(
            "Create",
            capability(app.calendar_capabilities.can_create),
            permission_color(app.calendar_capabilities.can_create),
        ),
        detail_line(
            "Rename",
            capability(app.calendar_capabilities.can_update),
            permission_color(app.calendar_capabilities.can_update),
        ),
        detail_line(
            "Set color",
            capability(app.calendar_capabilities.can_change_color),
            permission_color(app.calendar_capabilities.can_change_color),
        ),
        detail_line(
            "Delete",
            capability(app.calendar_capabilities.can_delete),
            permission_color(app.calendar_capabilities.can_delete),
        ),
        Line::from(""),
        Line::from(Span::styled(
            "The footer shows the actions for this calendar.",
            Style::default().fg(palette().muted),
        )),
    ];
    frame.render_widget(Paragraph::new(lines).wrap(Wrap { trim: true }), area);
}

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

pub(super) fn draw_calendar_create_form(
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
    for (index, field) in CalendarFormField::ALL.iter().copied().enumerate() {
        let offset = u16::try_from(index).unwrap_or(u16::MAX);
        let row = Rect::new(inner.x, inner.y.saturating_add(offset), inner.width, 1);
        let columns = Layout::horizontal([Constraint::Length(12), Constraint::Min(12)]).split(row);
        let selected = index == form.selected;
        frame.render_widget(
            Paragraph::new(format!("{}:", field.label())).style(
                Style::default()
                    .fg(if selected {
                        palette().accent
                    } else {
                        palette().muted
                    })
                    .add_modifier(if selected {
                        Modifier::BOLD
                    } else {
                        Modifier::empty()
                    }),
            ),
            columns[0],
        );
        let value = form.value_of(field, &app.calendar_sources);
        // The source field is a choice, not typed text.
        let value = if selected && field != CalendarFormField::Source {
            tail_display_width(&value, columns[1].width)
        } else {
            value
        };
        frame.render_widget(
            Paragraph::new(value).style(if selected {
                selection_style()
            } else {
                Style::default().fg(palette().text)
            }),
            columns[1],
        );
    }
    let source_rows = app
        .calendar_sources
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
        .collect::<Vec<_>>();
    let sources_area = Rect::new(
        inner.x,
        inner.y + 4,
        inner.width,
        inner.height.saturating_sub(4),
    );
    frame.render_widget(
        Paragraph::new(source_rows).wrap(Wrap { trim: true }),
        sources_area,
    );
}

/// Draws the rename or the color form. The attribute of the form gives the labels and the hint.
pub(super) fn draw_calendar_edit_form(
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
    frame.render_widget(
        Paragraph::new(label).style(
            Style::default()
                .fg(palette().accent)
                .add_modifier(Modifier::BOLD),
        ),
        columns[0],
    );
    frame.render_widget(
        Paragraph::new(tail_display_width(&form.value, columns[1].width)).style(selection_style()),
        columns[1],
    );
    let hint = match form.attribute {
        CalendarAttribute::Title => Paragraph::new("The calendar ID remains unchanged.")
            .style(Style::default().fg(palette().muted)),
        CalendarAttribute::Color if app.mutation_state == MutationState::Saving => {
            Paragraph::new(Line::from(Span::styled(
                "Changing color…",
                Style::default()
                    .fg(palette().accent)
                    .add_modifier(Modifier::BOLD),
            )))
        }
        CalendarAttribute::Color => Paragraph::new(Line::from(Span::styled(
            "Use the canonical #RRGGBB value.",
            Style::default().fg(palette().muted),
        ))),
    };
    frame.render_widget(hint, Rect::new(inner.x, inner.y + 2, inner.width, 1));
}

fn calendar_detail_lines(calendar: Option<&CalendarInfo>, app: &App) -> Vec<Line<'static>> {
    let Some(calendar) = calendar else {
        return vec![Line::from("Calendar was removed during refresh.")];
    };
    let permission = |allowed: bool| if allowed { "allowed" } else { "not allowed" };
    vec![
        Line::from(Span::styled(
            calendar.title.clone(),
            Style::default()
                .fg(palette().text)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        detail_line("Source", &calendar.account, palette().text),
        detail_line("ID", &calendar.id, palette().muted),
        detail_line(
            "Event changes",
            permission(calendar.permissions.can_modify_events),
            permission_color(calendar.permissions.can_modify_events),
        ),
        detail_line(
            "Metadata",
            permission(calendar.permissions.can_modify_metadata),
            permission_color(calendar.permissions.can_modify_metadata),
        ),
        detail_line(
            "Delete",
            permission(calendar.permissions.can_delete),
            permission_color(calendar.permissions.can_delete),
        ),
        Line::from(""),
        Line::from(Span::styled(
            "Backend capabilities",
            Style::default()
                .fg(palette().accent)
                .add_modifier(Modifier::BOLD),
        )),
        detail_line(
            "Create",
            capability(app.calendar_capabilities.can_create),
            permission_color(app.calendar_capabilities.can_create),
        ),
        detail_line(
            "Rename",
            capability(app.calendar_capabilities.can_update),
            permission_color(app.calendar_capabilities.can_update),
        ),
        detail_line(
            "Set color",
            capability(app.calendar_capabilities.can_change_color),
            permission_color(app.calendar_capabilities.can_change_color),
        ),
        detail_line(
            "Delete",
            capability(app.calendar_capabilities.can_delete),
            permission_color(app.calendar_capabilities.can_delete),
        ),
    ]
}

/// Gives the text of a backend capability.
fn capability(supported: bool) -> &'static str {
    if supported {
        "supported"
    } else {
        "unsupported"
    }
}

pub(super) fn draw_calendar_delete_confirm(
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
            Line::from(Span::styled(
                "Deleting calendar…",
                Style::default()
                    .fg(palette().accent)
                    .add_modifier(Modifier::BOLD),
            )),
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
}
