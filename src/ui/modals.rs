use super::key_hints::{FORM_HINT, HELP_KEY, PALETTE_KEY, RECURRING_SCOPE_HINT, event_action_hint};
use super::text::{
    centered, centered_fixed, detail_line, display_width, fit_into, format_alarm, popup_block,
    popup_padding, tail_display_width, time_text, wrap_words,
};
use super::theme::{calendar_color, palette, selection_style};
use crate::{
    app::{
        App, DeleteFlow, DragPreview, EditorMode, EventForm, FormField, PaletteCommand, QueryList,
        humanize_recurrence,
    },
    model::{Event, EventSpan},
};

use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap},
};

/// Renders presentation-only drag information above calendar grids. The
/// session owns this data; rendering it never selects, moves, or saves events.
pub(super) fn draw_drag_preview(frame: &mut Frame<'_>, app: &App, content: Rect) {
    let Some(preview) = app.drag_preview() else {
        return;
    };
    if content.width < 32 || content.height < 7 {
        return;
    }
    let width = content.width.min(58);
    let area = Rect::new(
        content
            .x
            .saturating_add(content.width.saturating_sub(width)),
        content.y,
        width,
        7,
    );
    let lines = match preview {
        DragPreview::Timed {
            title,
            original_start,
            original_end,
            proposed_start,
            proposed_end,
            current_target,
            ..
        } => {
            let original_start = original_start.with_timezone(&app.clock.zone());
            let original_end = original_end.with_timezone(&app.clock.zone());
            let proposed_start = proposed_start.with_timezone(&app.clock.zone());
            let proposed_end = proposed_end.with_timezone(&app.clock.zone());
            vec![
                Line::from(Span::styled(
                    title,
                    Style::default()
                        .fg(palette().text)
                        .add_modifier(Modifier::BOLD),
                )),
                Line::from(format!(
                    "From  {} {}–{}",
                    original_start.format("%a %-d %b"),
                    time_text(app, &original_start),
                    time_text(app, &original_end),
                )),
                Line::from(format!(
                    "To    {} {}–{}",
                    proposed_start.format("%a %-d %b"),
                    time_text(app, &proposed_start),
                    time_text(app, &proposed_end),
                )),
                Line::from(Span::styled(
                    drag_target_label(app, &current_target),
                    Style::default().fg(palette().muted),
                )),
            ]
        }
        DragPreview::AllDay {
            title,
            original_start_date,
            original_end_date_exclusive,
            proposed_start_date,
            proposed_end_date_exclusive,
            current_target,
            ..
        } => vec![
            Line::from(Span::styled(
                title,
                Style::default()
                    .fg(palette().text)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(format!(
                "From  [{original_start_date}, {original_end_date_exclusive})"
            )),
            Line::from(format!(
                "To    [{proposed_start_date}, {proposed_end_date_exclusive})"
            )),
            Line::from(Span::styled(
                drag_target_label(app, &current_target),
                Style::default().fg(palette().muted),
            )),
        ],
    };
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(lines)
            .block(
                Block::default()
                    .title(" Drag preview ")
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(palette().accent)),
            )
            .wrap(Wrap { trim: true }),
        area,
    );
}

/// Names the target of a drag. An event target shows its title, never its internal ID.
fn drag_target_label(app: &App, target: &crate::hit_test::CalendarHitTarget) -> String {
    match target {
        crate::hit_test::CalendarHitTarget::TimedSlot { date, minute } => format!(
            "Target  {} {:02}:{:02}",
            date.format("%a %-d %b"),
            minute / 60,
            minute % 60
        ),
        crate::hit_test::CalendarHitTarget::AllDayRow { date } => {
            format!("Target  all-day {date}")
        }
        crate::hit_test::CalendarHitTarget::EmptyCalendarCell { date } => {
            format!("Target  {date}")
        }
        crate::hit_test::CalendarHitTarget::ExistingEvent { event_id } => format!(
            "Target  event {}",
            app.snapshot
                .events
                .iter()
                .find(|event| event.id == *event_id)
                .map_or("", |event| event.display_title())
        ),
        crate::hit_test::CalendarHitTarget::OutsideCalendar => "Target  outside calendar".into(),
    }
}

pub(super) fn draw_quick_add(frame: &mut Frame<'_>, app: &App, input: &str, body: Rect) {
    let area = fit_into(
        centered(
            frame.area(),
            82.min(frame.area().width),
            42.min(frame.area().height),
        ),
        body,
    );
    frame.render_widget(Clear, area);
    let preview = app.quick_add_preview();
    let mut lines = vec![
        Line::from(vec![
            Span::styled(
                "> ",
                Style::default()
                    .fg(palette().accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(input.to_owned(), Style::default().fg(palette().text)),
            Span::styled("█", Style::default().fg(palette().accent)),
        ]),
        Line::from(""),
    ];
    if let (crate::quick_add::QuickAddStatus::Ready, Some(draft)) =
        (&preview.status, &preview.draft)
    {
        let calendar = app
            .snapshot
            .calendars
            .iter()
            .find(|calendar| calendar.id == draft.calendar_id)
            .map_or("—", |calendar| calendar.title.as_str());
        let (date, time) = match &draft.time {
            crate::model::EventTimeInput::Timed { start, end } => {
                let start = start.with_timezone(&app.clock.zone());
                let end = end.with_timezone(&app.clock.zone());
                (
                    start.format("%a %d %b %Y").to_string(),
                    format!("{} – {}", start.format("%H:%M"), end.format("%H:%M")),
                )
            }
            crate::model::EventTimeInput::AllDay {
                start_date,
                end_date_exclusive,
            } => (
                start_date.format("%a %d %b %Y").to_string(),
                format!(
                    "all-day through {}",
                    // Only `NaiveDate::MIN` lacks a predecessor; it then shows itself.
                    end_date_exclusive
                        .pred_opt()
                        .unwrap_or(*end_date_exclusive)
                        .format("%a %d %b %Y")
                ),
            ),
            crate::model::EventTimeInput::LegacyAllDayUnknown { .. } => {
                ("legacy all-day".into(), "all-day".into())
            }
        };
        lines.extend([
            Line::from(format!("Title       {}", draft.title)),
            Line::from(format!("Date        {date}")),
            Line::from(format!("Time        {time}")),
            Line::from(format!("Calendar    {calendar}")),
            Line::from(format!(
                "Location    {}",
                if draft.location.is_empty() {
                    "—"
                } else {
                    &draft.location
                }
            )),
            Line::from(""),
            Line::from(Span::styled(
                "Ctrl-S saves · Ctrl-E opens structured editor",
                Style::default().fg(palette().muted),
            )),
        ]);
    } else {
        let detail = preview
            .warnings
            .first()
            .map_or("Enter a title, date, or time", String::as_str);
        lines.push(Line::from(Span::styled(
            detail,
            Style::default().fg(palette().error),
        )));
    }
    frame.render_widget(
        Paragraph::new(lines)
            .wrap(Wrap { trim: true })
            .block(popup_block(" Quick Add ", " Esc cancel ", area)),
        area,
    );
}

pub(super) fn draw_details(frame: &mut Frame<'_>, app: &App, scroll: u16, body: Rect) {
    let area = details_area(frame.area(), body);
    frame.render_widget(Clear, area);
    let Some(event) = app.details_event_ref() else {
        return;
    };
    frame.render_widget(
        details_paragraph(app, event, area).scroll((scroll, 0)),
        area,
    );
}

/// Gives the largest Details scroll offset: the wrapped rows that do not fit into the popup.
pub(super) fn details_scroll_limit(app: &App, frame_area: Rect, body: Rect) -> Option<u16> {
    let event = app.details_event_ref()?;
    let area = details_area(frame_area, body);
    let rows = details_paragraph(app, event, area).line_count(area.width);
    Some(
        u16::try_from(rows)
            .unwrap_or(u16::MAX)
            .saturating_sub(area.height),
    )
}

/// The one rect of the Details popup, so that the draw and the scroll limit agree.
fn details_area(frame_area: Rect, body: Rect) -> Rect {
    fit_into(centered(frame_area, 72, 82), body)
}

/// Builds the Details text in its popup block, without the scroll offset.
fn details_paragraph(app: &App, event: &Event, area: Rect) -> Paragraph<'static> {
    let calendar = app.calendar(&event.calendar_id);
    let local_start = event.start.with_timezone(&app.clock.zone());
    let local_end = event.end.with_timezone(&app.clock.zone());
    let time = if event.all_day {
        "All day".to_owned()
    } else {
        format!(
            "{}–{}",
            time_text(app, &local_start),
            time_text(app, &local_end)
        )
    };
    let mut lines = vec![
        Line::from(Span::styled(
            event.display_title().to_owned(),
            Style::default()
                .fg(palette().text)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        detail_line(
            "Calendar",
            calendar.map_or("Unknown", |c| c.title.as_str()),
            calendar_color(calendar.map(|c| c.color.as_str())),
        ),
        detail_line(
            "Date",
            &event
                .display_start_date_in(&app.clock.zone())
                .format("%A, %-d %B %Y")
                .to_string(),
            palette().text,
        ),
        detail_line("Time", &time, palette().text),
    ];
    if !event.location.is_empty() {
        lines.push(detail_line("Location", &event.location, palette().text));
    }
    if let Some(organizer) = &event.organizer {
        lines.push(detail_line(
            "Organizer",
            &format!("{} {}", organizer.name, organizer.email),
            palette().text,
        ));
    }
    if !event.attendees.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Attendees (read-only via EventKit)",
            Style::default().fg(palette().muted),
        )));
        for attendee in &event.attendees {
            let marker = match attendee.status {
                crate::model::InvitationStatus::Accepted => "✓",
                crate::model::InvitationStatus::Declined => "×",
                crate::model::InvitationStatus::Tentative => "?",
                crate::model::InvitationStatus::Pending => "…",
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
            lines.push(Line::from(vec![
                Span::styled(format!("{marker} "), Style::default().fg(palette().accent)),
                Span::styled(name.to_owned(), Style::default().fg(palette().text)),
                Span::styled(
                    format!("  {}", metadata.join(" · ")),
                    Style::default().fg(palette().muted),
                ),
            ]));
        }
    }
    if !event.alarms.is_empty() {
        lines.push(detail_line(
            "Reminders",
            &event
                .alarms
                .iter()
                .map(|alarm| format_alarm(alarm, app.clock.zone()))
                .collect::<Vec<_>>()
                .join(", "),
            palette().text,
        ));
    }
    if event.has_recurrence {
        lines.push(detail_line(
            "Repeat",
            &humanize_recurrence(&event.recurrence),
            palette().text,
        ));
    }
    lines.push(detail_line(
        "Availability",
        &event.availability.to_string(),
        palette().text,
    ));
    if !event.url.is_empty() {
        lines.push(detail_line("URL", &event.url, palette().accent));
    }
    if !event.notes.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Notes",
            Style::default().fg(palette().muted),
        )));
        lines.push(Line::from(event.notes.clone()));
    }
    Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .block(popup_block(
            " Event Details ",
            " e edit · D duplicate · d delete · o open URL/location · j/k scroll · Esc close ",
            area,
        ))
}

pub(super) fn draw_search(frame: &mut Frame<'_>, app: &App, search: &QueryList, body: Rect) {
    let area = fit_into(centered(frame.area(), 78, 72), body);
    frame.render_widget(Clear, area);
    let rows = Layout::vertical([Constraint::Length(3), Constraint::Min(3)]).split(area);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                "/ ",
                Style::default()
                    .fg(palette().accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(search.query.clone(), Style::default().fg(palette().text)),
            Span::styled("█", Style::default().fg(palette().accent)),
        ]))
        .block(
            Block::default()
                .title(" Global Search ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(palette().accent)),
        ),
        rows[0],
    );
    let results = app.search_results_for(&search.query);
    let items = results
        .iter()
        .map(|event| {
            let when = if let Some((start, end_exclusive)) = event.all_day_date_range() {
                let inclusive_end = end_exclusive.pred_opt().unwrap_or(start);
                if start == inclusive_end {
                    format!("{} · all-day", start.format("%Y-%m-%d"))
                } else {
                    format!(
                        "{}–{} · all-day",
                        start.format("%Y-%m-%d"),
                        inclusive_end.format("%Y-%m-%d")
                    )
                }
            } else {
                event
                    .start
                    .with_timezone(&app.clock.zone())
                    .format(if app.config.time_format.eq_ignore_ascii_case("12h") {
                        "%Y-%m-%d %I:%M %p"
                    } else {
                        "%Y-%m-%d %H:%M"
                    })
                    .to_string()
            };
            let recurrence = if event.has_recurrence { "  ↻" } else { "" };
            ListItem::new(Line::from(vec![
                Span::styled(format!("{when}  "), Style::default().fg(palette().muted)),
                Span::styled(
                    event.display_title().to_owned(),
                    Style::default()
                        .fg(palette().text)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(recurrence, Style::default().fg(palette().accent)),
                Span::styled(
                    format!(
                        "  {}",
                        app.calendar(&event.calendar_id)
                            .map_or("", |c| c.title.as_str())
                    ),
                    Style::default().fg(calendar_color(
                        app.calendar(&event.calendar_id).map(|c| c.color.as_str()),
                    )),
                ),
            ]))
        })
        .collect::<Vec<_>>();
    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" {} results ", results.len()))
                .borders(Borders::LEFT | Borders::RIGHT | Borders::BOTTOM)
                .border_style(Style::default().fg(palette().border)),
        )
        .highlight_style(selection_style())
        .highlight_symbol("▶ ");
    let mut state = ListState::default().with_selected(if results.is_empty() {
        None
    } else {
        Some(search.selected)
    });
    frame.render_stateful_widget(list, rows[1], &mut state);
}

pub(super) fn draw_palette(
    frame: &mut Frame<'_>,
    app: &App,
    palette_state: &QueryList,
    body: Rect,
) {
    let area = fit_into(
        centered_fixed(
            frame.area(),
            frame
                .area()
                .width
                .saturating_mul(3)
                .saturating_div(4)
                .max(36),
            14.min(frame.area().height),
        ),
        body,
    );
    frame.render_widget(Clear, area);
    let rows = Layout::vertical([Constraint::Length(3), Constraint::Min(2)]).split(area);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                "> ",
                Style::default()
                    .fg(palette().accent)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                palette_state.query.clone(),
                Style::default().fg(palette().text),
            ),
            Span::styled("█", Style::default().fg(palette().accent)),
        ]))
        .block(
            popup_block(" Command Palette ", " Esc close ", rows[0])
                .padding(popup_padding(rows[0].height, 1)),
        ),
        rows[0],
    );
    let commands = app.palette_entries_for(&palette_state.query);
    let items = commands
        .iter()
        .map(|entry| {
            let label_style = if entry.enabled {
                Style::default().fg(palette().text)
            } else {
                Style::default().fg(palette().muted)
            };
            let suffix = if entry.enabled {
                String::new()
            } else {
                format!("  — {}", entry.unavailable_reason())
            };
            ListItem::new(Line::from(vec![
                Span::styled(entry.command.label(), label_style),
                Span::styled(
                    if entry.command.key_hint().is_empty() {
                        String::new()
                    } else {
                        format!("  [{}]", entry.command.key_hint())
                    },
                    Style::default().fg(palette().accent),
                ),
                Span::styled(suffix, Style::default().fg(palette().muted)),
            ]))
        })
        .collect::<Vec<_>>();
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::LEFT | Borders::RIGHT | Borders::BOTTOM)
                .border_style(Style::default().fg(palette().accent)),
        )
        .highlight_symbol("▶ ")
        .highlight_style(selection_style());
    let mut state = ListState::default().with_selected(if commands.is_empty() {
        None
    } else {
        Some(palette_state.selected)
    });
    frame.render_stateful_widget(list, rows[1], &mut state);
}

pub(super) fn draw_date_jump(frame: &mut Frame<'_>, input: &str, body: Rect) {
    let area = fit_into(
        centered_fixed(
            frame.area(),
            56.min(frame.area().width),
            7.min(frame.area().height),
        ),
        body,
    );
    frame.render_widget(Clear, area);
    let text = vec![
        Line::from(vec![
            Span::styled("Go to date: ", Style::default().fg(palette().muted)),
            Span::styled(input.to_owned(), Style::default().fg(palette().text)),
            Span::styled("█", Style::default().fg(palette().accent)),
        ]),
        Line::from(Span::styled(
            "YYYY-MM-DD · DD.MM.YYYY · today · tomorrow",
            Style::default().fg(palette().muted),
        )),
    ];
    frame.render_widget(
        Paragraph::new(text).block(popup_block(
            " Go to Date ",
            " Enter apply · Esc cancel ",
            area,
        )),
        area,
    );
}

pub(super) fn draw_form(frame: &mut Frame<'_>, app: &App, form: &EventForm, body: Rect) {
    let area = fit_into(centered(frame.area(), 84, 92), body);
    frame.render_widget(Clear, area);
    let title = match &form.editor_mode {
        EditorMode::Create => " Create Event ",
        EditorMode::Edit { .. } => " Edit Event ",
        EditorMode::Duplicate { .. } => " Duplicate Event ",
    };
    let visible_fields = form.visible_fields();
    let field_rows = u16::try_from(visible_fields.len()).unwrap_or(u16::MAX);
    // The fields and the repeat summary below them.
    let inner_block = popup_block(
        title,
        " Tab field · ←/→ choices · Ctrl-S save · Esc cancel ",
        area,
    )
    .padding(popup_padding(area.height, field_rows.saturating_add(1)));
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
        let columns = Layout::horizontal([Constraint::Length(16), Constraint::Min(10)]).split(row);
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
        frame.render_widget(
            Paragraph::new(value).style(if selected {
                selection_style()
            } else {
                Style::default().fg(palette().text)
            }),
            columns[1],
        );
    }
    if inner.height > available {
        frame.render_widget(
            Paragraph::new(format!("Repeat summary: {}", form.recurrence.summary()))
                .style(Style::default().fg(palette().muted)),
            Rect::new(inner.x, inner.y + available, inner.width, 1),
        );
    }
}

/// Gives the first shown row of a list, so that the selected row stays in the `rows` shown.
fn first_visible_row(selected: usize, rows: usize) -> usize {
    selected.saturating_sub(rows.saturating_sub(1))
}

pub(super) fn draw_discard_confirm(frame: &mut Frame<'_>, body: Rect) {
    let area = fit_into(
        centered_fixed(
            frame.area(),
            46.min(frame.area().width),
            7.min(frame.area().height),
        ),
        body,
    );
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(vec![
            Line::from("Save changes before closing?"),
            Line::from(Span::styled(
                "Y save · N discard · Esc continue editing",
                Style::default().fg(palette().muted),
            )),
        ])
        .block(popup_block(" Unsaved Changes ", "", area)),
        area,
    );
}

pub(super) fn draw_recurring_scope(frame: &mut Frame<'_>, title: &str, body: Rect) {
    let area = fit_into(centered_fixed(frame.area(), 52, 9), body);
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(vec![
            Line::from("1  This occurrence"),
            Line::from("2  This and future events"),
            Line::from(""),
            Line::from(Span::styled(
                "Esc  Cancel",
                Style::default().fg(palette().muted),
            )),
        ])
        .alignment(Alignment::Center)
        .block(popup_block(&format!(" {title} "), "", area)),
        area,
    );
}

pub(super) fn draw_delete(frame: &mut Frame<'_>, app: &App, flow: &DeleteFlow, body: Rect) {
    let area = fit_into(centered_fixed(frame.area(), 58, 9), body);
    frame.render_widget(Clear, area);
    // The delete acts on the event of the flow, not on the current selection.
    let title = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == flow.event_id)
        .map_or("event", |event| event.display_title());
    let scope = match flow.span() {
        EventSpan::ThisEvent => "This occurrence",
        EventSpan::FutureEvents => "This and future events",
    };
    let text = Text::from(vec![
        Line::from(format!("Delete “{title}”?")),
        Line::from(""),
        Line::from(format!("Scope: {scope}")),
        Line::from(""),
        Line::from(Span::styled(
            "Y / Enter confirm · N / Esc cancel",
            Style::default().fg(palette().muted),
        )),
    ]);
    frame.render_widget(
        Paragraph::new(text)
            .alignment(Alignment::Center)
            .block(popup_block(" Confirm Delete ", "", area)),
        area,
    );
}

pub(super) fn draw_help(frame: &mut Frame<'_>, scroll: u16, body: Rect) {
    let area = fit_into(centered(frame.area(), 72, 82), body);
    frame.render_widget(Clear, area);
    let block = popup_block(
        " Keyboard Shortcuts ",
        " j/k scroll · PgUp/PgDn · ? / Esc close ",
        area,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let lines = help_lines(usize::from(inner.width));
    let max_scroll = lines.len().saturating_sub(usize::from(inner.height));
    let start = usize::from(scroll).min(max_scroll);
    frame.render_widget(
        Paragraph::new(lines.into_iter().skip(start).collect::<Vec<_>>()),
        inner,
    );
}

/// One entry of the help overlay.
enum HelpEntry {
    /// A section title.
    Heading(&'static str),
    /// A key and what it does. The descriptions start in one column.
    Key(String, String),
    /// A line of text without a key column.
    Text(String),
    /// An empty line between the sections.
    Blank,
}

/// The columns between the longest key and the descriptions.
const HELP_KEY_GAP: usize = 3;

/// Gives the help entries. The key text comes from the palette commands where one exists.
fn help_entries() -> Vec<HelpEntry> {
    use HelpEntry::{Blank, Heading, Key, Text};
    let key = |key: &str, description: &str| Key(key.to_owned(), description.to_owned());
    let command = |command: PaletteCommand, description: &str| key(command.key_hint(), description);
    let views = [
        PaletteCommand::Day,
        PaletteCommand::Week,
        PaletteCommand::Month,
        PaletteCommand::Agenda,
    ]
    .map(PaletteCommand::key_hint)
    .join(" ");
    vec![
        Heading("Navigation"),
        Text("Day/Agenda: j/k or ↑/↓ select an event".into()),
        Text("Month: h/l or ←/→ day · j/k or ↑/↓ week · Tab event".into()),
        Text("Week: h/l or ←/→ day · j/k week".into()),
        command(PaletteCommand::Today, "Today"),
        key(&views, "Day / week / month / agenda view"),
        key("H/L", "Previous / next period"),
        Blank,
        Heading("Events"),
        command(PaletteCommand::NewEvent, "New event"),
        command(PaletteCommand::QuickAdd, "Quick Add"),
        command(PaletteCommand::EditEvent, "Edit selected event"),
        command(PaletteCommand::DuplicateEvent, "Duplicate selected event"),
        command(PaletteCommand::DeleteEvent, "Delete selected event"),
        key(
            &format!(
                "{} / {}",
                PaletteCommand::Undo.key_hint(),
                PaletteCommand::Redo.key_hint()
            ),
            "Undo / redo confirmed action",
        ),
        key("Enter", "Event details"),
        key("Alt-h/l", "Move selected event by one day"),
        key("Alt-j/k", "Move selected timed event by the time step"),
        key("J/K", "Make selected timed event longer / shorter"),
        Blank,
        Heading("Search, timeline & calendars"),
        command(PaletteCommand::Search, "Search events"),
        key(PALETTE_KEY, "Command palette"),
        key("PgUp/PgDn", "Scroll the Day and Week timeline"),
        command(PaletteCommand::ToggleSidebar, "Calendar sidebar"),
        key("Space", "Show or hide the selected calendar in the sidebar"),
        key(
            "[ / ]",
            "Select the previous / next calendar in the sidebar",
        ),
        key("gc", "Calendar Manager: create, rename, color, delete"),
        command(PaletteCommand::Refresh, "Refresh"),
        command(PaletteCommand::RetryVisibleRange, "Retry the visible range"),
        Blank,
        Heading("Details, editor & mouse"),
        Text(format!(
            "Details: {} · o open URL/location",
            event_action_hint()
        )),
        Text(format!("Editor: {FORM_HINT}")),
        Text(format!("Recurring: {RECURRING_SCOPE_HINT}")),
        Text("Mouse: click selects; drag moves through the same safe event workflow".into()),
        Blank,
        key(HELP_KEY, "This help"),
        key("q", "Quit in normal mode"),
        key("Esc", "Close overlays"),
    ]
}

/// Lays out the help in `width` columns: one key column, and wrapped descriptions to its right.
fn help_lines(width: usize) -> Vec<Line<'static>> {
    let entries = help_entries();
    let key_column = entries
        .iter()
        .filter_map(|entry| match entry {
            HelpEntry::Key(key, _) => Some(display_width(key)),
            _ => None,
        })
        .max()
        .unwrap_or(0)
        + HELP_KEY_GAP;
    let heading_style = Style::default()
        .fg(palette().accent)
        .add_modifier(Modifier::BOLD);
    let mut lines = Vec::new();
    for entry in entries {
        match entry {
            HelpEntry::Heading(title) => lines.push(Line::from(Span::styled(title, heading_style))),
            HelpEntry::Blank => lines.push(Line::from("")),
            HelpEntry::Text(text) => {
                lines.extend(wrap_words(&text, width).into_iter().map(Line::from));
            }
            HelpEntry::Key(key, description) => {
                let wrapped = wrap_words(&description, width.saturating_sub(key_column).max(1));
                for (index, part) in wrapped.into_iter().enumerate() {
                    let label = if index == 0 { key.as_str() } else { "" };
                    let padding = key_column.saturating_sub(display_width(label));
                    lines.push(Line::from(format!("{label}{}{part}", " ".repeat(padding))));
                }
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use crate::app::{Clock, ClockZone};
    use crate::{
        app::{App, View},
        backend::CalendarBackend,
        config::Config,
        hit_test::CalendarHitTarget,
        model::{AuthorizationStatus, Snapshot},
        ui::draw,
    };
    use chrono::{Duration, Utc};
    use ratatui::{Terminal, backend::TestBackend};

    #[tokio::test]
    async fn an_event_drag_target_shows_the_title_and_not_the_id() {
        let app = crate::ui::test_support::dense_day_app(1, false).await;
        let target = CalendarHitTarget::ExistingEvent {
            event_id: "dense-0".into(),
        };
        assert_eq!(
            super::drag_target_label(&app, &target),
            "Target  event Dense event 0"
        );
    }

    #[test]
    fn the_form_scrolls_to_keep_the_selected_field_visible() {
        assert_eq!(super::first_visible_row(0, 15), 0);
        assert_eq!(super::first_visible_row(14, 15), 0);
        assert_eq!(super::first_visible_row(15, 15), 1);
        assert_eq!(super::first_visible_row(3, 0), 3);
    }

    #[test]
    fn the_help_aligns_every_key_row_and_wraps_into_the_description_column() {
        let lines = super::help_lines(53)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        assert!(lines.iter().all(|line| super::display_width(line) <= 53));
        let column = |key: &str| {
            let line = lines
                .iter()
                .find(|line| line.starts_with(&format!("{key} ")))
                .unwrap();
            let rest = line.strip_prefix(key).unwrap();
            line.len() - rest.trim_start().len()
        };
        assert_eq!(column("n"), 14);
        assert_eq!(column("gd gw gm ga"), 14);
        assert_eq!(column("u / Ctrl-R"), 14);
        let space = lines
            .iter()
            .position(|line| line.starts_with("Space "))
            .unwrap();
        assert!(lines[space + 1].starts_with(&" ".repeat(14)));
        assert!(!lines.iter().any(|line| line.contains("read-only")));
    }

    #[tokio::test]
    async fn drag_preview_renders_and_cancellation_removes_it_without_mutation() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let events = backend
            .events(
                Utc::now() - Duration::days(7),
                Utc::now() + Duration::days(7),
                &[],
            )
            .await
            .unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events,
                authorization: AuthorizationStatus::FullAccess,
                updated_at: None,
            },
        );
        app.view = View::Day;
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap()
            .clone();
        let original_events = app.snapshot.events.clone();
        assert!(app.start_drag_session(
            event.id.clone(),
            CalendarHitTarget::ExistingEvent {
                event_id: event.id.clone(),
            },
        ));
        assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
            date: event.start.with_timezone(&ClockZone::Machine).date_naive(),
            minute: 15 * 60,
        }));

        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect::<String>();
        assert!(rendered.contains("Drag preview"));
        assert!(rendered.contains("Architecture review"));
        assert!(rendered.contains("From"));
        assert!(rendered.contains("Target"));
        assert_eq!(app.snapshot.events, original_events);

        app.cancel_drag_session();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect::<String>();
        assert!(!rendered.contains("Drag preview"));
        assert_eq!(app.snapshot.events, original_events);
    }

    #[tokio::test]
    async fn all_day_drag_preview_renders_floating_date_ranges() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let start = Clock::System.today();
        let mut event = backend
            .events(
                Utc::now() - Duration::days(7),
                Utc::now() + Duration::days(7),
                &[],
            )
            .await
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        event.id = "preview-all-day".into();
        event.calendar_id = "personal".into();
        event.all_day = true;
        event.all_day_start_date = Some(start);
        event.all_day_end_date_exclusive = Some(start + Duration::days(2));
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events: vec![event.clone()],
                authorization: AuthorizationStatus::FullAccess,
                updated_at: None,
            },
        );
        app.view = View::Month;
        app.active_date = start;
        assert!(app.start_drag_session(
            event.id.clone(),
            CalendarHitTarget::ExistingEvent { event_id: event.id },
        ));
        assert!(
            app.update_drag_preview(CalendarHitTarget::EmptyCalendarCell {
                date: start + Duration::days(4),
            })
        );

        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content
            .iter()
            .map(ratatui::buffer::Cell::symbol)
            .collect::<String>();
        assert!(rendered.contains("Drag preview"));
        assert!(rendered.contains(&format!("From  [{start}, {})", start + Duration::days(2))));
        assert!(rendered.contains(&format!(
            "To    [{}, {})",
            start + Duration::days(4),
            start + Duration::days(6)
        )));
        assert!(!rendered.contains("UTC"));
    }

    #[tokio::test]
    async fn the_delete_popup_names_the_event_of_the_flow() {
        let mut app = crate::ui::test_support::dense_day_app(2, false).await;
        app.view = View::Day;
        app.enter_modal(crate::app::Modal::Delete(crate::app::DeleteFlow {
            event_id: "dense-1".into(),
            recurrence_scope: None,
        }));
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = crate::ui::test_support::rendered(&terminal);
        assert!(contents.contains("Delete “Dense event 1”?"), "{contents}");
    }

    #[tokio::test]
    async fn a_long_form_value_keeps_its_end_visible_at_80_columns() {
        let mut app = crate::ui::test_support::dense_day_app(1, false).await;
        app.view = View::Day;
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
    async fn a_choice_field_keeps_the_start_of_its_text() {
        let mut app = crate::ui::test_support::dense_day_app(1, false).await;
        app.view = View::Day;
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
