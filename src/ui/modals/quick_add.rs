use super::prompt_line;
use crate::{
    app::App,
    model::EventTimeInput,
    quick_add::{QuickAddDraft, QuickAddStatus},
    ui::{
        text::{centered, centered_fixed, fit_into, popup_block, time_text},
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

/// The rows of the popup: 2 borders, 2 padding rows, the input, a blank row, 5 fields, a blank
/// row and the hint. Change it with `draft_lines` and `popup_block`.
const MIN_HEIGHT: u16 = 13;

/// Draws the Quick Add input with a preview of the draft, so that the user sees the parse result.
pub(in crate::ui) fn draw_quick_add(frame: &mut Frame<'_>, app: &App, input: &str, body: Rect) {
    let sized = centered(frame.area(), 82, 42);
    // A small terminal gets enough rows for the preview, not only the input.
    let height = sized.height.max(MIN_HEIGHT).min(frame.area().height);
    let area = fit_into(centered_fixed(frame.area(), sized.width, height), body);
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
                format!("{} – {}", time_text(app, &start), time_text(app, &end)),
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

#[cfg(test)]
mod tests {
    use crate::{
        app::{App, Zoom},
        ui::{
            test_support::{
                fixed_berlin_app, popup_rows, popup_style_of, press, render_buffer, type_text,
            },
            theme::palette,
        },
    };
    use crossterm::event::KeyCode;
    use ratatui::{buffer::Buffer, style::Modifier};

    const TITLE: &str = " Quick Add ";

    /// The rows below the draft fields, the same for every ready draft.
    const HINT: [&str; 2] = ["", " Ctrl-S saves · Ctrl-E opens structured editor"];

    /// Opens Quick Add with `a` and types `input`, as the user does.
    async fn quick_add_app(input: &str) -> App {
        let mut app = fixed_berlin_app(|_| {}).await;
        press(&mut app, KeyCode::Char('a'));
        type_text(&mut app, input);
        app
    }

    async fn quick_add(input: &str) -> Buffer {
        render_buffer(&mut quick_add_app(input).await, 120, 40)
    }

    #[tokio::test]
    async fn the_preview_lists_an_all_day_draft_with_its_location() {
        let rows = popup_rows(&quick_add("Offsite tomorrow all-day @Berlin").await, TITLE);
        assert_eq!(
            rows[..8],
            [
                "",
                " > Offsite tomorrow all-day @Berlin█",
                "",
                " Title       Offsite",
                " Date        Thu 15 Jan 2026",
                " Time        all-day through Thu 15 Jan 2026",
                " Calendar    Work",
                " Location    Berlin",
            ]
        );
        assert_eq!(rows[8..10], HINT);
    }

    #[tokio::test]
    async fn the_preview_of_a_timed_draft_shows_the_range_and_no_location() {
        // The 7-day grid fills the popup area, so a missing clear shows in the blank cells.
        let mut app = fixed_berlin_app(|_| {}).await;
        type_text(&mut app, "++++++a");
        assert_eq!(app.zoom, Zoom::Days(7));
        type_text(&mut app, "Lunch tomorrow 12:30");
        let buffer = render_buffer(&mut app, 120, 40);
        let rows = popup_rows(&buffer, TITLE);
        assert_eq!(
            rows[3..8],
            [
                " Title       Lunch",
                " Date        Thu 15 Jan 2026",
                " Time        12:30 – 13:30",
                " Calendar    Work",
                " Location    —",
            ]
        );
        assert_eq!(rows[8..], [HINT[0], HINT[1], "", "", "", ""]);
        assert_eq!(
            popup_style_of(&buffer, TITLE, "Ctrl-S"),
            (palette().muted, Modifier::empty())
        );
        assert_eq!(
            popup_style_of(&buffer, TITLE, "Title"),
            (palette().text, Modifier::empty())
        );
    }

    #[tokio::test]
    async fn an_invalid_input_shows_the_first_parser_warning_in_the_error_color() {
        let buffer = quick_add("Meeting @").await;
        assert_eq!(
            popup_rows(&buffer, TITLE)[..5],
            ["", " > Meeting @█", "", " Location is empty", ""]
        );
        assert_eq!(
            popup_style_of(&buffer, TITLE, "Location"),
            (palette().error, Modifier::empty())
        );
    }

    #[tokio::test]
    async fn the_preview_follows_the_12h_time_format() {
        let mut app = quick_add_app("Lunch tomorrow 12:30").await;
        app.config.time_format = "12h".into();
        let rows = popup_rows(&render_buffer(&mut app, 120, 40), TITLE);
        assert_eq!(rows[5], " Time        12:30 PM – 1:30 PM");
    }

    #[tokio::test]
    async fn an_80x24_terminal_shows_the_draft_preview() {
        let mut app = quick_add_app("Lunch tomorrow 12:30").await;
        let rows = popup_rows(&render_buffer(&mut app, 80, 24), TITLE);
        assert_eq!(
            rows.iter().skip(1).take(9).collect::<Vec<_>>(),
            [
                " > Lunch tomorrow 12:30█",
                "",
                " Title       Lunch",
                " Date        Thu 15 Jan 2026",
                " Time        12:30 – 13:30",
                " Calendar    Work",
                " Location    —",
                HINT[0],
                HINT[1],
            ]
        );
    }
}
