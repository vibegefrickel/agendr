//! The Years level: the years from 1970 as a year selector. It shows no events.

use super::{
    text::{content_block, draw_empty},
    theme::{selection_style, title_block_style, today_style},
};
use crate::{
    app::App,
    layout::{FIRST_YEAR, LAST_YEAR, YearsLayout},
};
use chrono::Datelike;
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::Style,
    text::Span,
    widgets::Paragraph,
};

/// Draws the title block and one cell for each year of the grid.
pub(super) fn draw_years(
    frame: &mut Frame<'_>,
    app: &App,
    layout: Option<&YearsLayout>,
    area: Rect,
) {
    let block = content_block();
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let title = format!("{FIRST_YEAR} – {LAST_YEAR}");
    let Some(layout) = layout else {
        draw_empty(
            frame,
            inner,
            &title,
            "The terminal is too small for the Years level",
        );
        return;
    };
    // The range sits in a block on top, as the year does in the Year.
    frame.render_widget(
        Paragraph::new(Span::styled(format!(" {title} "), title_block_style()))
            .alignment(Alignment::Center),
        layout.title,
    );
    let this_year = app.clock.today().year();
    let selected = app.active_date.year();
    for cell in &layout.cells {
        let style = year_style(cell.year, this_year, selected);
        frame.render_widget(
            Paragraph::new(Span::styled(format!(" {} ", cell.year), style)),
            cell.rect,
        );
    }
}

/// Gives the style of a year: the current year wins over the selection, as today does in the
/// Year.
fn year_style(year: i32, this_year: i32, selected: i32) -> Style {
    if year == this_year {
        today_style()
    } else if year == selected {
        selection_style()
    } else {
        Style::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{app::Clock, config::Config, layout::years_layout, model::Snapshot};
    use chrono::{NaiveDate, TimeZone as _};
    use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};

    fn drawn(app: &App, width: u16, height: u16) -> Buffer {
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal
            .draw(|frame| {
                let layout = years_layout(frame.area());
                draw_years(frame, app, layout.as_ref(), frame.area());
            })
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

    /// Gives the style of the first digit of `year`.
    fn style_of(buffer: &Buffer, year: i32) -> Style {
        let layout = years_layout(buffer.area).unwrap();
        let cell = layout.cell_of(year).unwrap().rect;
        buffer[(cell.x + 1, cell.y)].style()
    }

    #[test]
    fn the_buffer_shows_the_title_and_one_decade_per_row() {
        let app = app_on(NaiveDate::from_ymd_opt(1981, 3, 2).unwrap());
        let buffer = drawn(&app, 100, 34);
        let layout = years_layout(buffer.area).unwrap();
        let title = row_text(&buffer, layout.title.y);
        assert!(title.contains(" 1970 – 2069 "), "{title}");
        let first_row = row_text(&buffer, layout.cell_of(1970).unwrap().rect.y);
        assert!(first_row.contains("1970"), "{first_row}");
        assert!(first_row.contains("1979"), "{first_row}");
        assert!(!first_row.contains("1980"), "{first_row}");
        let last_row = row_text(&buffer, layout.cell_of(2069).unwrap().rect.y);
        assert!(last_row.contains("2060"), "{last_row}");
    }

    #[test]
    fn the_selected_year_and_the_current_year_are_marked() {
        let app = app_on(NaiveDate::from_ymd_opt(1981, 3, 2).unwrap());
        let buffer = drawn(&app, 100, 34);
        assert_eq!(
            style_of(&buffer, 1981).add_modifier,
            selection_style().add_modifier
        );
        assert_eq!(style_of(&buffer, 2026).fg, today_style().fg);
        assert_eq!(
            style_of(&buffer, 2026).add_modifier,
            today_style().add_modifier
        );
        assert_eq!(
            style_of(&buffer, 1982).add_modifier,
            Style::default().add_modifier
        );
    }

    #[test]
    fn the_current_year_keeps_the_today_style_when_it_is_selected() {
        let app = app_on(NaiveDate::from_ymd_opt(2026, 11, 5).unwrap());
        let buffer = drawn(&app, 100, 34);
        assert_eq!(style_of(&buffer, 2026).fg, today_style().fg);
    }

    #[test]
    fn a_small_area_draws_inside_the_area_only() {
        let app = app_on(NaiveDate::from_ymd_opt(2026, 11, 5).unwrap());
        let buffer = drawn(&app, 40, 12);
        assert!((0..12).any(|y| row_text(&buffer, y).contains("too small")));
    }
}
