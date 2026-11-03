use super::theme::palette;
use crate::app::{App, ClockZone, View};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Weekday};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Padding, Paragraph},
};
use unicode_width::UnicodeWidthStr;

/// Gives the ISO week of a row that starts on `first_day`. A row that starts on Sunday takes
/// the week of its Monday, because the ISO week starts on Monday.
pub(super) fn iso_week_of_row(first_day: NaiveDate) -> u32 {
    let anchor = if first_day.weekday() == Weekday::Sun {
        first_day + Duration::days(1)
    } else {
        first_day
    };
    anchor.iso_week().week()
}

/// Measures a whole string like ratatui does. A sum over characters misses emoji sequences.
pub(super) fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// Gives the borderless view block, so that the grid fills the content area up to the separator.
pub(super) fn content_block() -> Block<'static> {
    Block::default().padding(Padding::horizontal(1))
}

/// Gives a bordered pane with a title for the Calendar Manager.
pub(super) fn bordered_content_block(title: Line<'static>) -> Block<'static> {
    Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(palette().border))
        .padding(Padding::horizontal(1))
}

pub(super) fn date_title(app: &App) -> String {
    match app.view {
        View::Day => app.active_date.format("%A, %B %-d, %Y").to_string(),
        View::Week => {
            let (start, end) = app.view_range();
            format!(
                "{} – {}",
                start.with_timezone(&app.clock.zone()).format("%b %-d"),
                (end - Duration::seconds(1))
                    .with_timezone(&app.clock.zone())
                    .format("%b %-d, %Y")
            )
        }
        View::Month => app.active_date.format("%B %Y").to_string(),
        View::Agenda => format!("Agenda from {}", app.active_date.format("%B %-d, %Y")),
    }
}

pub(super) fn truncate_display_width(text: &str, max_width: usize) -> String {
    if display_width(text) <= max_width {
        return text.to_owned();
    }
    if max_width == 0 {
        return String::new();
    }
    if max_width == 1 {
        return "…".into();
    }
    // The prefix is measured as a string, so that a sequence keeps the width of the whole.
    let mut result = String::new();
    for character in text.chars() {
        result.push(character);
        if display_width(&result) > max_width - 1 {
            result.pop();
            break;
        }
    }
    // A joiner at the end would join the ellipsis to the emoji.
    result.truncate(result.trim_end_matches('\u{200d}').len());
    result.push('…');
    result
}

/// Gives the part of an edited value that fits `width` columns. The edit happens at the end,
/// so a long value shows its last line and drops the start. A `↵` marks earlier lines.
pub(super) fn tail_display_width(value: &str, width: u16) -> String {
    let mut width = usize::from(width);
    let line = value.rsplit('\n').next().unwrap_or_default();
    let marker = if line.len() < value.len() { "↵" } else { "" };
    width = width.saturating_sub(display_width(marker));
    if display_width(line) <= width {
        return format!("{marker}{line}");
    }
    if width == 0 {
        return marker.to_owned();
    }
    let mut tail = String::new();
    for character in line.chars().rev() {
        tail.insert(0, character);
        if display_width(&tail) > width - 1 {
            tail.remove(0);
            break;
        }
    }
    format!("{marker}…{tail}")
}

/// The rows of a popup block around its content: the two borders and the vertical padding.
const POPUP_FRAME_ROWS: u16 = 4;

/// Drops the vertical padding of a popup that is too short for it, so that no content row is lost.
pub(super) fn popup_padding(area_height: u16, content_rows: u16) -> Padding {
    if area_height >= content_rows.saturating_add(POPUP_FRAME_ROWS) {
        Padding::uniform(1)
    } else {
        Padding::horizontal(1)
    }
}

/// Gives the frame of a popup in `area`; the bottom hint shortens to the width of the popup.
pub(super) fn popup_block(title: &str, bottom: &str, area: Rect) -> Block<'static> {
    let mut block = Block::default()
        .title(title.to_owned())
        .borders(Borders::ALL)
        .border_style(Style::default().fg(palette().accent))
        .style(Style::default().fg(palette().text))
        .padding(Padding::uniform(1));
    // A blank hint draws no title gap in the bottom border.
    if !bottom.trim().is_empty() {
        let hint = fit_hint(bottom, usize::from(area.width.saturating_sub(2)));
        block = block.title_bottom(Line::from(hint).alignment(Alignment::Center));
    }
    block
}

/// Shortens a hint of " · " items to `width` columns. It drops the first items, because the
/// last items (such as "Esc close") are the most important. One item that is too wide truncates.
pub(super) fn fit_hint(hint: &str, width: usize) -> String {
    if display_width(hint) <= width {
        return hint.to_owned();
    }
    let mut items = hint.trim().split(" · ").collect::<Vec<_>>();
    while items.len() > 1 {
        items.remove(0);
        let text = format!(" {} ", items.join(" · "));
        if display_width(&text) <= width {
            return text;
        }
    }
    truncate_display_width(&format!(" {} ", items.join(" · ")), width)
}

/// Moves a popup that overlaps the edges of the body into `bounds`, and shortens it to fit.
pub(super) fn fit_into(popup: Rect, bounds: Rect) -> Rect {
    if popup.y >= bounds.y && popup.bottom() <= bounds.bottom() {
        return popup;
    }
    let height = popup.height.min(bounds.height);
    Rect::new(
        popup.x,
        bounds.y + (bounds.height - height) / 2,
        popup.width,
        height,
    )
}

/// The advice that a view shows when the terminal is too small for its grid.
pub(super) const TOO_SMALL_HINT: &str = "Resize to at least 80×24";

/// Breaks `text` at spaces into lines of at most `width` columns; a longer word is truncated.
pub(super) fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let word = truncate_display_width(word, width);
        if line.is_empty() {
            line = word;
        } else if display_width(&line) + 1 + display_width(&word) <= width {
            line.push(' ');
            line.push_str(&word);
        } else {
            lines.push(std::mem::replace(&mut line, word));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}

/// Centers a bold title and a muted subtitle in `area`, wrapped to its width.
pub(super) fn draw_empty(frame: &mut Frame<'_>, area: Rect, title: &str, subtitle: &str) {
    if area.height < 2 || area.width == 0 {
        return;
    }
    let width = usize::from(area.width);
    let title_style = Style::default()
        .fg(palette().text)
        .add_modifier(Modifier::BOLD);
    let subtitle_style = Style::default().fg(palette().muted);
    let lines = wrap_words(title, width)
        .into_iter()
        .map(|line| Line::from(Span::styled(line, title_style)))
        .chain(
            wrap_words(subtitle, width)
                .into_iter()
                .map(|line| Line::from(Span::styled(line, subtitle_style))),
        )
        .take(usize::from(area.height))
        .collect::<Vec<_>>();
    let height = u16::try_from(lines.len()).unwrap_or(area.height);
    frame.render_widget(
        Paragraph::new(lines).alignment(Alignment::Center),
        Rect::new(
            area.x,
            area.y + (area.height - height) / 2,
            area.width,
            height,
        ),
    );
}

/// Gives a label and its value. The label column is 14 wide, and a longer label keeps one space.
pub(super) fn detail_line(label: &str, value: &str, color: Color) -> Line<'static> {
    Line::from(vec![
        Span::styled(
            format!("{label:<13} "),
            Style::default().fg(palette().muted),
        ),
        Span::styled(value.to_owned(), Style::default().fg(color)),
    ])
}

pub(super) fn format_alarm(alarm: &crate::model::Alarm, zone: ClockZone) -> String {
    if let Some(seconds) = alarm.relative_seconds {
        let seconds = seconds.abs();
        if seconds % 86400 == 0 {
            format!("{} day(s) before", seconds / 86400)
        } else if seconds % 3600 == 0 {
            format!("{} hour(s) before", seconds / 3600)
        } else {
            format!("{} minute(s) before", seconds / 60)
        }
    } else {
        alarm
            .absolute_date
            .map(|d| d.with_timezone(&zone).format("%Y-%m-%d %H:%M").to_string())
            .unwrap_or_default()
    }
}

pub(super) fn time_text(app: &App, time: &DateTime<ClockZone>) -> String {
    if app.config.time_format.eq_ignore_ascii_case("12h") {
        time.format("%-I:%M %p").to_string()
    } else {
        time.format("%H:%M").to_string()
    }
}

pub(super) fn hour_text(app: &App, hour: u32) -> String {
    if app.config.time_format.eq_ignore_ascii_case("12h") {
        let suffix = if hour < 12 { "AM" } else { "PM" };
        let display = match hour % 12 {
            0 => 12,
            value => value,
        };
        format!("{display:>2} {suffix}")
    } else {
        format!("{hour:02}:00")
    }
}

pub(super) fn centered(area: Rect, width_percent: u16, height_percent: u16) -> Rect {
    let width = area
        .width
        .saturating_mul(width_percent)
        .saturating_div(100)
        .max(20);
    let height = area
        .height
        .saturating_mul(height_percent)
        .saturating_div(100)
        .max(6);
    centered_fixed(area, width.min(area.width), height.min(area.height))
}

pub(super) fn centered_fixed(area: Rect, width: u16, height: u16) -> Rect {
    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width.min(area.width),
        height.min(area.height),
    )
}

#[cfg(test)]
mod tests {
    use crate::{
        app::View,
        ui::{
            draw,
            test_support::{august_27_mixed_event_app, fixture_local_utc, rendered},
        },
    };
    use chrono::NaiveDate;
    use ratatui::{Terminal, backend::TestBackend, layout::Rect, text::Line, widgets::Padding};

    #[test]
    fn the_width_of_a_string_counts_emoji_sequences_like_ratatui() {
        assert_eq!(super::display_width("❤️ Party"), 8);
        assert_eq!(super::display_width("👨‍👩‍👧"), 2);
        for text in ["❤️ Party", "👨‍👩‍👧 Family day", "Übergrößenträger"] {
            for max in 0..12 {
                let fitted = super::truncate_display_width(text, max);
                assert!(super::display_width(&fitted) <= max, "{fitted:?} in {max}");
            }
        }
    }

    #[test]
    fn an_edited_value_shows_its_end_within_the_width() {
        assert_eq!(super::tail_display_width("short", 10), "short");
        assert_eq!(super::tail_display_width("0123456789", 6), "…56789");
        assert_eq!(
            super::tail_display_width("first\nsecond line", 8),
            "↵…d line"
        );
        // A note that ends with a line break shows the marker and the empty last line.
        assert_eq!(super::tail_display_width("first\n", 8), "↵");
        assert_eq!(super::tail_display_width("Ünïcödé 🎉🎉🎉", 6), "…🎉🎉");
    }

    #[test]
    fn a_detail_line_keeps_a_space_after_a_long_label() {
        let text = |line: Line<'_>| line.to_string();
        let palette = crate::ui::palette();
        assert_eq!(
            text(super::detail_line("ID", "work", palette.text)),
            "ID            work"
        );
        assert_eq!(
            text(super::detail_line("Event changes", "allowed", palette.text)),
            "Event changes allowed"
        );
        assert_eq!(
            text(super::detail_line(
                "Backend create",
                "supported",
                palette.text
            )),
            "Backend create supported"
        );
    }

    #[test]
    fn words_wrap_at_spaces_and_long_words_truncate() {
        assert_eq!(
            super::wrap_words("Terminal is too small for the time grid", 36),
            ["Terminal is too small for the time", "grid"]
        );
        assert_eq!(
            super::wrap_words("Resize to at least 80×24", 36),
            ["Resize to at least 80×24"]
        );
        assert_eq!(
            super::wrap_words("Kalenderübersicht ok", 8),
            ["Kalende…", "ok"]
        );
        assert!(super::wrap_words("   ", 10).is_empty());
    }

    #[test]
    fn a_blank_hint_leaves_the_bottom_border_closed() {
        let area = Rect::new(0, 0, 20, 5);
        let mut buffer = ratatui::buffer::Buffer::empty(area);
        ratatui::widgets::Widget::render(
            super::popup_block(" Delete ", " ", area),
            area,
            &mut buffer,
        );
        let bottom = (0..20).map(|x| buffer[(x, 4)].symbol()).collect::<String>();
        assert_eq!(bottom, format!("└{}┘", "─".repeat(18)));
    }

    #[test]
    fn a_long_hint_drops_its_first_items_and_keeps_the_last() {
        let hint =
            " e edit · D duplicate · d delete · o open URL/location · j/k scroll · Esc close ";
        assert_eq!(super::fit_hint(hint, 80), hint);
        assert_eq!(
            super::fit_hint(hint, 55),
            " o open URL/location · j/k scroll · Esc close "
        );
        assert_eq!(super::fit_hint(hint, 12), " Esc close ");
        assert_eq!(super::fit_hint(hint, 6), " Esc …");
    }

    #[test]
    fn a_popup_that_crosses_the_edges_of_the_body_moves_into_the_body() {
        let body = Rect::new(0, 3, 80, 19);
        assert_eq!(
            super::fit_into(Rect::new(11, 2, 57, 19), body),
            Rect::new(11, 3, 57, 19)
        );
        assert_eq!(
            super::fit_into(Rect::new(6, 1, 67, 22), body),
            Rect::new(6, 3, 67, 19)
        );
        assert_eq!(
            super::fit_into(Rect::new(10, 5, 50, 10), body),
            Rect::new(10, 5, 50, 10)
        );
    }

    #[test]
    fn a_short_popup_drops_the_vertical_padding() {
        assert_eq!(super::popup_padding(3, 1), Padding::horizontal(1));
        assert_eq!(super::popup_padding(5, 1), Padding::uniform(1));
        assert_eq!(super::popup_padding(19, 16), Padding::horizontal(1));
        assert_eq!(super::popup_padding(20, 16), Padding::uniform(1));
        let block = super::popup_block(" Command Palette ", "", Rect::new(0, 0, 40, 3))
            .padding(super::popup_padding(3, 1));
        assert_eq!(block.inner(Rect::new(0, 0, 40, 3)).height, 1);
    }

    #[test]
    fn the_layout_inner_area_matches_the_drawn_content_block() {
        for area in [
            Rect::new(0, 3, 120, 35),
            Rect::new(28, 3, 92, 35),
            Rect::new(0, 0, 3, 1),
            Rect::new(5, 5, 0, 0),
        ] {
            assert_eq!(
                crate::layout::content_inner(area),
                super::content_block().inner(area),
                "{area:?}"
            );
        }
    }

    #[tokio::test]
    async fn month_and_agenda_titles_follow_active_date_not_a_long_event_start() {
        let mut app = august_27_mixed_event_app().await;
        let long_event = app
            .snapshot
            .events
            .iter_mut()
            .find(|event| event.title == "Maxim Granitskiy-Vacation")
            .unwrap();
        long_event.start = fixture_local_utc("2026-07-20 00:00");
        long_event.end = fixture_local_utc("2026-09-02 23:59");
        app.active_date = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();

        app.view = View::Agenda;
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let agenda = rendered(&terminal);
        assert!(agenda.contains("Agenda from August 27, 2026"), "{agenda:?}");
        assert!(!agenda.contains("Agenda from July 20, 2026"), "{agenda:?}");

        app.view = View::Month;
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let month = rendered(&terminal);
        assert!(month.contains("August 2026"), "{month:?}");
        assert!(!month.contains("July 2026"), "{month:?}");
    }
}
