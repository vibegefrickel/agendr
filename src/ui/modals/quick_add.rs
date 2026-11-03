use super::prompt_line;
use crate::{
    app::App,
    model::EventTimeInput,
    quick_add::{QuickAddDraft, QuickAddStatus},
    ui::{
        text::{centered, fit_into, popup_block},
        theme::palette,
    },
};
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{Clear, Paragraph, Wrap},
};

/// Draws the Quick Add input with a preview of the draft, so that the user sees the parse result.
pub(in crate::ui) fn draw_quick_add(frame: &mut Frame<'_>, app: &App, input: &str, body: Rect) {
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
    let mut lines = vec![prompt_line("> ", input), Line::from("")];
    if let (QuickAddStatus::Ready, Some(draft)) = (&preview.status, &preview.draft) {
        lines.extend(draft_lines(app, draft));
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

/// Lists the fields of a parsed draft, so that the user sees what Ctrl-S saves.
fn draft_lines(app: &App, draft: &QuickAddDraft) -> Vec<Line<'static>> {
    let calendar = app
        .snapshot
        .calendars
        .iter()
        .find(|calendar| calendar.id == draft.calendar_id)
        .map_or("—", |calendar| calendar.title.as_str());
    let (date, time) = date_and_time_text(app, &draft.time);
    let location = if draft.location.is_empty() {
        "—"
    } else {
        &draft.location
    };
    vec![
        Line::from(format!("Title       {}", draft.title)),
        Line::from(format!("Date        {date}")),
        Line::from(format!("Time        {time}")),
        Line::from(format!("Calendar    {calendar}")),
        Line::from(format!("Location    {location}")),
        Line::from(""),
        Line::from(Span::styled(
            "Ctrl-S saves · Ctrl-E opens structured editor",
            Style::default().fg(palette().muted),
        )),
    ]
}

/// Formats the date and the time range of a draft in the zone of the app.
fn date_and_time_text(app: &App, time: &EventTimeInput) -> (String, String) {
    match time {
        EventTimeInput::Timed { start, end } => {
            let start = start.with_timezone(&app.clock.zone());
            let end = end.with_timezone(&app.clock.zone());
            (
                start.format("%a %d %b %Y").to_string(),
                format!("{} – {}", start.format("%H:%M"), end.format("%H:%M")),
            )
        }
        EventTimeInput::AllDay {
            start_date,
            end_date_exclusive,
        } => (
            start_date.format("%a %d %b %Y").to_string(),
            format!(
                "all-day through {}",
                // Only `NaiveDate::MIN` has no predecessor. It shows itself.
                end_date_exclusive
                    .pred_opt()
                    .unwrap_or(*end_date_exclusive)
                    .format("%a %d %b %Y")
            ),
        ),
        EventTimeInput::LegacyAllDayUnknown { .. } => ("legacy all-day".into(), "all-day".into()),
    }
}
