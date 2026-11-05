use crate::{
    app::{App, humanize_recurrence},
    model::{Attendee, Event, InvitationStatus},
    ui::{
        text::{centered, detail_line, fit_into, format_alarm, popup_block, time_text},
        theme::{calendar_color, emphasis_style, palette},
    },
};
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};

/// Draws the details of the selected event. The scroll offset moves the text.
pub(in crate::ui) fn draw_details(frame: &mut Frame<'_>, app: &App, scroll: u16, body: Rect) {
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
pub(in crate::ui) fn details_scroll_limit(app: &App, frame_area: Rect, body: Rect) -> Option<u16> {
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
            emphasis_style(),
        )),
        Line::from(""),
        detail_line(
            "Calendar",
            calendar.map_or("Unknown", |calendar| calendar.title.as_str()),
            calendar_color(calendar.map(|calendar| calendar.color.as_str())),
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
        lines.extend(event.attendees.iter().map(attendee_line));
    }
    lines.extend(settings_lines(app, event));
    if !event.notes.is_empty() {
        lines.push(Line::from(""));
        lines.push(Line::from(Span::styled(
            "Notes",
            Style::default().fg(palette().muted),
        )));
        // `Line::from` keeps a line break as text, so each note line gets its own row.
        lines.extend(event.notes.lines().map(|note| Line::from(note.to_owned())));
    }
    Paragraph::new(lines)
        .wrap(Wrap { trim: false })
        .block(popup_block(
            " Event Details ",
            " e edit · D duplicate · d delete · o open URL/location · j/k scroll · Esc close ",
            area,
        ))
}

/// Shows an attendee with a status marker and the role details.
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

/// Lists the reminders, the repeat rule, the availability and the URL of an event.
fn settings_lines(app: &App, event: &Event) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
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
    lines
}

#[cfg(test)]
mod tests {
    use super::attendee_line;
    use crate::{
        app::{App, Modal, Zoom},
        model::{Alarm, Attendee, Availability, Event, InvitationStatus},
        ui::{
            test_support::{
                FIXTURE_DAY, fixed_berlin_app, popup_rows, popup_style_of, press, render_buffer,
                type_text,
            },
            theme::{calendar_color, palette},
        },
    };
    use crossterm::event::KeyCode;
    use ratatui::{
        style::{Modifier, Style},
        text::{Line, Span},
    };

    const TITLE: &str = " Event Details ";

    /// Builds an Agenda app with only the seeded Gym event of the fixture day, changed by
    /// `change`.
    async fn app_with_gym(change: impl FnOnce(&mut Event)) -> App {
        fixed_berlin_app(|events| {
            events.retain(|event| event.id == "mock-gym");
            change(&mut events[0]);
        })
        .await
    }

    /// Draws `app` and gives the rows of the Details popup, as the user sees them.
    fn render(app: &mut App, width: u16, height: u16) -> Vec<String> {
        popup_rows(&render_buffer(app, width, height), TITLE)
    }

    fn attendee(name: &str, email: &str, status: InvitationStatus) -> Attendee {
        Attendee {
            name: name.into(),
            email: email.into(),
            status,
            ..Attendee::default()
        }
    }

    #[tokio::test]
    async fn details_list_every_field_of_a_full_event_in_order() {
        let mut app = app_with_gym(|gym| {
            gym.location = "Gym hall".into();
            gym.organizer = Some(attendee(
                "Olga",
                "olga@example.com",
                InvitationStatus::Accepted,
            ));
            gym.attendees = vec![
                Attendee {
                    role: "required".into(),
                    participant_type: "person".into(),
                    ..attendee("Anna", "anna@example.com", InvitationStatus::Accepted)
                },
                attendee("", "bo@example.com", InvitationStatus::Declined),
            ];
            gym.alarms = vec![
                Alarm {
                    relative_seconds: Some(-900),
                    absolute_date: None,
                    is_editable: true,
                },
                Alarm {
                    relative_seconds: Some(-86400),
                    absolute_date: None,
                    is_editable: true,
                },
            ];
            gym.availability = Availability::Free;
            gym.url = "https://example.com/gym".into();
            gym.notes = "Bring shoes".into();
        })
        .await;
        press(&mut app, KeyCode::Enter);
        let buffer = render_buffer(&mut app, 100, 40);
        assert_eq!(
            popup_rows(&buffer, TITLE)[..20],
            [
                "",
                " Gym",
                "",
                " Calendar      Personal",
                " Date          Wednesday, 14 January 2026",
                " Time          18:00–19:30",
                " Location      Gym hall",
                " Organizer     Olga olga@example.com",
                "",
                " Attendees (read-only via EventKit)",
                " ✓ Anna  accepted · required · person",
                " × bo@example.com  declined",
                " Reminders     15 minute(s) before, 1 day(s) before",
                " Availability  free",
                " URL           https://example.com/gym",
                "",
                " Notes",
                " Bring shoes",
                "",
                "",
            ]
        );
        let text = palette().text;
        let muted = palette().muted;
        assert_eq!(
            popup_style_of(&buffer, TITLE, "Gym "),
            (text, Modifier::BOLD)
        );
        assert_eq!(
            popup_style_of(&buffer, TITLE, "Calendar "),
            (muted, Modifier::empty())
        );
        assert_eq!(
            popup_style_of(&buffer, TITLE, "Personal"),
            (
                calendar_color(Some(personal_color(&app))),
                Modifier::empty()
            )
        );
        assert_eq!(
            popup_style_of(&buffer, TITLE, "Gym hall"),
            (text, Modifier::empty())
        );
        assert_eq!(
            popup_style_of(&buffer, TITLE, "Attendees"),
            (muted, Modifier::empty())
        );
        assert_eq!(
            popup_style_of(&buffer, TITLE, "Notes"),
            (muted, Modifier::empty())
        );
        assert_eq!(
            popup_style_of(&buffer, TITLE, "Bring"),
            (text, Modifier::empty())
        );
        assert_eq!(
            popup_style_of(&buffer, TITLE, "https"),
            (palette().accent, Modifier::empty())
        );
    }

    fn personal_color(app: &App) -> &str {
        app.calendar("personal").unwrap().color.as_str()
    }

    #[tokio::test]
    async fn details_of_a_plain_all_day_event_show_only_the_fixed_rows() {
        let mut app = app_with_gym(|gym| {
            gym.all_day = true;
            gym.all_day_start_date = Some(FIXTURE_DAY);
            gym.all_day_end_date_exclusive = Some(FIXTURE_DAY.succ_opt().unwrap());
        })
        .await;
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            render(&mut app, 100, 40)[..9],
            [
                "",
                " Gym",
                "",
                " Calendar      Personal",
                " Date          Wednesday, 14 January 2026",
                " Time          All day",
                " Availability  busy",
                "",
                "",
            ]
        );
    }

    #[tokio::test]
    async fn details_show_each_line_of_multi_line_notes_in_its_own_row() {
        let mut app = app_with_gym(|gym| gym.notes = "Bring shoes\nand a towel".into()).await;
        press(&mut app, KeyCode::Enter);
        assert_eq!(
            render(&mut app, 100, 40)[7..12],
            ["", " Notes", " Bring shoes", " and a towel", ""]
        );
    }

    #[tokio::test]
    async fn j_scrolls_long_details_text_up_by_one_row() {
        let mut app = app_with_gym(|gym| {
            gym.notes = "Note line ".repeat(40);
        })
        .await;
        press(&mut app, KeyCode::Enter);
        let rows = render(&mut app, 60, 20);
        press(&mut app, KeyCode::Char('j'));
        let Some(Modal::Details { scroll }) = app.modal() else {
            panic!("Details stays open");
        };
        assert_eq!(*scroll, 1);
        let scrolled = render(&mut app, 60, 20);
        // The padding rows of the popup stay. The text between them moves up by one row.
        let last = rows.len() - 1;
        assert_eq!(rows[1..4], [" Gym", "", " Calendar      Personal"]);
        assert_eq!(scrolled[1..3], ["", " Calendar      Personal"]);
        assert_eq!(scrolled[1..last - 1], rows[2..last]);
        assert_eq!((rows[last].as_str(), scrolled[last].as_str()), ("", ""));
    }

    #[tokio::test]
    async fn details_over_the_seven_day_grid_show_a_wide_title_and_clear_the_rest() {
        // The 7-day grid fills the popup area, so a missing clear shows in the blank cells.
        let mut app = app_with_gym(|gym| gym.title = "会議 Gym".into()).await;
        type_text(&mut app, "++++++");
        assert_eq!(app.zoom, Zoom::Days(7));
        press(&mut app, KeyCode::Enter);
        let rows = render(&mut app, 100, 40);
        assert_eq!(
            rows[..7],
            [
                "",
                " 会議 Gym",
                "",
                " Calendar      Personal",
                " Date          Wednesday, 14 January 2026",
                " Time          18:00–19:30",
                " Availability  busy",
            ]
        );
        assert_eq!(rows[7..], vec![""; rows.len() - 7]);
    }

    #[test]
    fn attendee_lines_mark_each_status_and_skip_unknown_roles() {
        let marker = Style::default().fg(palette().accent);
        let name = Style::default().fg(palette().text);
        let metadata = Style::default().fg(palette().muted);
        let line = |symbol: &str, who: &str, details: &str| {
            Line::from(vec![
                Span::styled(format!("{symbol} "), marker),
                Span::styled(who.to_owned(), name),
                Span::styled(format!("  {details}"), metadata),
            ])
        };
        let cases = [
            (
                Attendee {
                    role: "unknown".into(),
                    participant_type: "unknown".into(),
                    ..attendee("", "a@example.com", InvitationStatus::Accepted)
                },
                line("✓", "a@example.com", "accepted"),
            ),
            (
                Attendee {
                    role: "chair".into(),
                    ..attendee("Bo", "", InvitationStatus::Declined)
                },
                line("×", "Bo", "declined · chair"),
            ),
            (
                Attendee {
                    participant_type: "room".into(),
                    ..attendee("Cem", "", InvitationStatus::Tentative)
                },
                line("?", "Cem", "maybe · room"),
            ),
            (
                Attendee {
                    is_current_user: true,
                    ..attendee("Dana", "", InvitationStatus::Pending)
                },
                line("…", "Dana", "pending · you"),
            ),
            (
                attendee("Eli", "", InvitationStatus::Delegated),
                line("•", "Eli", "delegated"),
            ),
            (
                attendee("Fay", "", InvitationStatus::Unknown),
                line("•", "Fay", "unknown"),
            ),
        ];
        for (input, expected) in cases {
            assert_eq!(attendee_line(&input), expected, "{input:?}");
        }
    }
}
