use crate::{
    app::{App, humanize_recurrence},
    model::{Attendee, Event, InvitationStatus},
    ui::{
        calendar_colors::calendar_color_of,
        text::{
            centered, detail_line, detail_lines, fit_into, format_alarm, popup_block, time_text,
        },
        theme::{emphasis_style, palette},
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
    let mut lines = header_lines(app, event);
    if !event.attendees.is_empty() {
        lines.extend(section_heading("Attendees (read-only via EventKit)"));
        lines.extend(event.attendees.iter().map(attendee_line));
    }
    lines.extend(settings_lines(app, event));
    if !event.notes.is_empty() {
        lines.extend(section_heading("Notes"));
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

/// Gives the title and the facts that every event has, then the location and the organizer.
fn header_lines(app: &App, event: &Event) -> Vec<Line<'static>> {
    let calendar = app.calendar(&event.calendar_id);
    let mut lines = vec![
        Line::from(Span::styled(
            event.display_title().to_owned(),
            emphasis_style(),
        )),
        Line::from(""),
        detail_line(
            "Calendar",
            calendar.map_or("Unknown", |calendar| calendar.title.as_str()),
            calendar_color_of(&app.snapshot.calendars, &event.calendar_id),
        ),
        detail_line(
            "Date",
            &event
                .display_start_date_in(&app.clock.zone())
                .format("%A, %-d %B %Y")
                .to_string(),
            palette().text,
        ),
        detail_line("Time", &time_range(app, event), palette().text),
    ];
    lines.extend(detail_lines(
        "Location",
        event.location_lines(),
        palette().text,
    ));
    if let Some(organizer) = &event.organizer {
        lines.push(detail_line(
            "Organizer",
            &format!("{} {}", organizer.name, organizer.email),
            palette().text,
        ));
    }
    lines
}

/// Gives the time span of an event in the app zone, or "All day".
fn time_range(app: &App, event: &Event) -> String {
    if event.all_day {
        return "All day".to_owned();
    }
    let zone = app.clock.zone();
    format!(
        "{}–{}",
        time_text(app, &event.start.with_timezone(&zone)),
        time_text(app, &event.end.with_timezone(&zone))
    )
}

/// Gives a blank row and a muted heading, the start of an optional section.
fn section_heading(title: &'static str) -> [Line<'static>; 2] {
    [
        Line::from(""),
        Line::from(Span::styled(title, Style::default().fg(palette().muted))),
    ]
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
mod tests;
