//! The Year level: twelve small months as a day selector. It shows no events.

use super::{
    text::{content_block, draw_empty},
    theme::{
        emphasis_style, heading_style, is_weekend, selection_style, title_block_style, today_style,
        weekend_style,
    },
};
use crate::{
    app::App,
    layout::{YearLayout, YearMonthBlock, year_layout},
};
use chrono::{Datelike, NaiveDate, Weekday};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::Style,
    text::{Line, Span},
    widgets::Paragraph,
};

/// The columns of a day number and the space after it. The number ends this far from the cell end.
const DAY_TEXT_SLOT: u16 = 3;

/// Draws the twelve months of the year of the active date.
pub(super) fn draw_year(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let block = content_block();
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let Some(layout) = year_layout(app, area) else {
        draw_empty(
            frame,
            inner,
            &app.active_date.format("%Y").to_string(),
            "The terminal is too small for the Year level",
        );
        return;
    };
    // The year sits in a block on top, as the month name does in the Month.
    let title = format!(" {} ", app.active_date.format("%Y"));
    frame.render_widget(
        Paragraph::new(Span::styled(title, title_block_style())).alignment(Alignment::Center),
        layout.title,
    );
    let weekdays = weekday_row(&layout);
    let today = app.clock.today();
    for month in &layout.months {
        draw_month(frame, app, month, &weekdays, today);
    }
}

/// Builds the weekday row once per frame, because every month shows the same row.
fn weekday_row(layout: &YearLayout) -> Line<'static> {
    let width = usize::from(layout.scale.cell_width);
    layout
        .weekday_order
        .iter()
        .map(|weekday| {
            let label = format!("{} ", weekday_label(*weekday));
            Span::styled(format!("{label:>width$}"), heading_style())
        })
        .collect()
}

/// Gives the two-letter name of a weekday.
fn weekday_label(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "Mo",
        Weekday::Tue => "Tu",
        Weekday::Wed => "We",
        Weekday::Thu => "Th",
        Weekday::Fri => "Fr",
        Weekday::Sat => "Sa",
        Weekday::Sun => "Su",
    }
}

/// Draws the title, the weekday row and the day numbers of one month.
fn draw_month(
    frame: &mut Frame<'_>,
    app: &App,
    month: &YearMonthBlock,
    weekdays: &Line<'static>,
    today: NaiveDate,
) {
    let title_style = if month.first_day.month() == app.active_date.month() {
        emphasis_style()
    } else {
        Style::default()
    };
    let title = month.first_day.format("%B").to_string();
    frame.render_widget(
        Paragraph::new(Span::styled(title, title_style)),
        month.title,
    );
    frame.render_widget(weekdays, month.weekdays);
    for cell in &month.days {
        let style = day_style(cell.date, today, app.active_date);
        let text = format!("{:>2}", cell.date.day());
        frame.render_widget(
            Paragraph::new(Span::styled(text, style)),
            Rect::new(
                cell.rect.x + cell.rect.width - DAY_TEXT_SLOT,
                cell.rect.y,
                2,
                1,
            ),
        );
    }
}

/// Gives the style of a day: today wins over the selection, as in the time grid header, and a
/// weekend day gets the shade.
fn day_style(date: NaiveDate, today: NaiveDate, selected: NaiveDate) -> Style {
    if date == today {
        today_style()
    } else if date == selected {
        selection_style()
    } else if is_weekend(date) {
        weekend_style()
    } else {
        Style::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Clock, config::Config, model::Snapshot};
    use chrono::TimeZone as _;
    use ratatui::{Terminal, backend::TestBackend, buffer::Buffer, style::Color};

    fn drawn(app: &App, width: u16, height: u16) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| draw_year(frame, app, frame.area()))
            .unwrap();
        terminal.backend().buffer().clone()
    }

    fn row_text(buffer: &Buffer, y: u16) -> String {
        (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect()
    }

    /// Builds an app whose fixed clock says 5 November 2026 and whose selected day is `date`.
    fn app_on(date: NaiveDate) -> App {
        let now = chrono_tz::Europe::Berlin
            .with_ymd_and_hms(2026, 11, 5, 12, 0, 0)
            .unwrap();
        let mut app = App::with_clock(Config::default(), Snapshot::default(), Clock::Fixed(now));
        app.active_date = date;
        app
    }

    #[test]
    fn the_buffer_shows_the_titles_the_weekdays_and_the_day_numbers() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
        let app = app_on(date);
        let buffer = drawn(&app, 120, 40);
        let layout = year_layout(&app, Rect::new(0, 0, 120, 40)).unwrap();
        let january = &layout.months[0];
        assert!(row_text(&buffer, january.title.y).contains("January"));
        assert!(row_text(&buffer, january.weekdays.y).contains("Mo Tu We Th Fr Sa Su"));
        let last = january.days.last().unwrap();
        assert_eq!(buffer[(last.rect.x, last.rect.y)].symbol(), "3");
        assert_eq!(buffer[(last.rect.x + 1, last.rect.y)].symbol(), "1");
    }

    #[test]
    fn the_year_sits_in_a_title_block_above_the_months() {
        let app = app_on(NaiveDate::from_ymd_opt(2026, 11, 5).unwrap());
        let buffer = drawn(&app, 120, 40);
        let layout = year_layout(&app, Rect::new(0, 0, 120, 40)).unwrap();
        let row = row_text(&buffer, layout.title.y);
        let start = u16::try_from(row.find(" 2026 ").unwrap()).unwrap();
        assert_eq!(
            buffer[(start, layout.title.y)].style().add_modifier,
            title_block_style().add_modifier
        );
        // The block sits in the middle of the row, and the month titles start below it.
        assert!(start > 50 && start < 70, "{start}");
        assert!(layout.months[0].title.y > layout.title.y);
    }

    #[test]
    fn the_selected_day_and_the_selected_month_title_are_marked() {
        let date = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
        let app = app_on(date);
        let buffer = drawn(&app, 120, 40);
        let layout = year_layout(&app, Rect::new(0, 0, 120, 40)).unwrap();
        let cell_of = |day: NaiveDate| {
            layout
                .cells()
                .find(|cell| cell.date == day)
                .map(|cell| buffer[(cell.rect.x, cell.rect.y)].style())
                .unwrap()
        };
        assert_eq!(cell_of(date).add_modifier, selection_style().add_modifier);
        let other = NaiveDate::from_ymd_opt(2026, 11, 6).unwrap();
        assert_eq!(cell_of(other).add_modifier, Style::default().add_modifier);
        let title_style = |index: usize| {
            let title = layout.months[index].title;
            buffer[(title.x, title.y)].style().add_modifier
        };
        assert_eq!(title_style(10), emphasis_style().add_modifier);
        assert_ne!(title_style(10), title_style(9));
    }

    #[test]
    fn today_uses_the_today_style_when_it_is_not_selected() {
        let app = app_on(NaiveDate::from_ymd_opt(2026, 11, 10).unwrap());
        let buffer = drawn(&app, 120, 40);
        let layout = year_layout(&app, Rect::new(0, 0, 120, 40)).unwrap();
        let style_of = |day: u32| {
            let date = NaiveDate::from_ymd_opt(2026, 11, day).unwrap();
            let cell = layout.cells().find(|cell| cell.date == date).unwrap();
            buffer[(cell.rect.x, cell.rect.y)].style()
        };
        assert_eq!(
            app.clock.today(),
            NaiveDate::from_ymd_opt(2026, 11, 5).unwrap()
        );
        assert_eq!(style_of(5).add_modifier, today_style().add_modifier);
        assert_eq!(style_of(5).fg, today_style().fg);
        assert_eq!(style_of(6).add_modifier, Style::default().add_modifier);
    }

    #[test]
    fn today_keeps_the_today_style_when_it_is_selected() {
        let today = NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
        let app = app_on(today);
        assert_eq!(app.clock.today(), today);
        let buffer = drawn(&app, 120, 40);
        let layout = year_layout(&app, Rect::new(0, 0, 120, 40)).unwrap();
        let cell = layout.cells().find(|cell| cell.date == today).unwrap();
        let style = buffer[(cell.rect.x, cell.rect.y)].style();
        assert_eq!(style.fg, today_style().fg);
        assert_eq!(style.add_modifier, today_style().add_modifier);
    }

    #[test]
    fn a_weekend_day_gets_the_shade_and_a_weekday_keeps_the_terminal_background() {
        let app = app_on(NaiveDate::from_ymd_opt(2026, 11, 10).unwrap());
        let buffer = drawn(&app, 120, 40);
        let layout = year_layout(&app, Rect::new(0, 0, 120, 40)).unwrap();
        let background_of = |day: u32| {
            let date = NaiveDate::from_ymd_opt(2026, 11, day).unwrap();
            let cell = layout.cells().find(|cell| cell.date == date).unwrap();
            buffer[(cell.rect.x, cell.rect.y)].style().bg
        };
        // 7 November 2026 is a Saturday, 8 November a Sunday, 9 November a Monday.
        assert_eq!(background_of(7), weekend_style().bg);
        assert_eq!(background_of(8), weekend_style().bg);
        assert_eq!(background_of(9), Some(Color::Reset));
        // The selected day and today keep their own styles.
        assert_eq!(background_of(10), Some(Color::Reset));
    }

    #[test]
    fn a_small_area_draws_inside_the_area_only() {
        let app = app_on(NaiveDate::from_ymd_opt(2026, 11, 5).unwrap());
        let buffer = drawn(&app, 40, 12);
        assert!((0..12).any(|y| row_text(&buffer, y).contains("too small")));
    }
}
