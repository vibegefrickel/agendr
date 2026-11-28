use super::*;
use crate::layout::FrameLayout;
use crate::test_time::{santiago, utc};
use crate::ui::calendar_colors::calendar_color_of;
use crate::ui::theme::accent_style;
use crate::{
    app::{Clock, Zoom},
    config::Config,
    hit_test::{CalendarHitGeometry, CalendarHitTarget},
    model::Snapshot,
    ui::{
        calendar_hit_geometry, draw,
        test_support::{dense_day_app, fixture_local_time, fixture_local_utc},
    },
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::{
    SignedDuration,
    civil::{Weekday, date},
};
use ratatui::{Terminal, backend::TestBackend, style::Color};
use tuilibr::frame::buffer;
use unicode_width::UnicodeWidthChar;

#[tokio::test]
async fn a_sunday_week_row_shows_the_iso_week_of_its_monday() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Month;
    app.config.week_start = "sunday".into();
    // November 1, 2026 is a Sunday. Monday, November 2 is in ISO week 45.
    app.active_date = date(2026, 11, 15);
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    // The status line holds the time of the system clock, so only the grid rows count.
    let buffer = terminal.backend().buffer();
    let contents = (0..38)
        .flat_map(|y| (0..120).map(move |x| buffer[(x, y)].symbol().to_owned()))
        .collect::<String>();
    assert!(contents.contains("45"), "{contents}");
    assert!(!contents.contains("44"), "{contents}");
}

#[tokio::test]
async fn month_cell_reports_dense_event_overflow_inside_the_cell() {
    let mut app = dense_day_app(10, false).await;
    app.zoom = Zoom::Month;
    assert_eq!(app.visible_events().len(), 10);

    let mut terminal = Terminal::new(TestBackend::new(120, 19)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = buffer::joined(terminal.backend().buffer());
    assert!(
        contents.contains(&format!("▶ {} +10", app.active_date.day())),
        "{contents:?}"
    );
}

#[tokio::test]
async fn month_uses_shared_visible_rows_for_overflow_and_hit_identity() {
    let mut app = dense_day_app(10, false).await;
    app.zoom = Zoom::Month;
    let area = Rect::new(0, 0, 120, 35);
    let Some(CalendarHitGeometry::Month(geometry)) = calendar_hit_geometry(&app, area) else {
        panic!("month geometry must be available");
    };
    let visible = geometry
        .event_regions
        .iter()
        .filter(|region| region.event_id.starts_with("dense-"))
        .collect::<Vec<_>>();
    assert_eq!(visible.len(), 2, "two rows plus one overflow row fit");
    for region in &visible {
        assert!(matches!(
            &geometry.hit_test(region.rect.x, region.rect.y),
            CalendarHitTarget::ExistingEvent { event_id } if event_id == &region.event_id
        ));
    }

    let hidden_id = "dense-9";
    assert!(
        !visible.iter().any(|region| region.event_id == hidden_id),
        "the overflow marker must not pretend that hidden events have visible rows"
    );
    app.selected_event = app
        .visible_events()
        .iter()
        .position(|event| event.id == hidden_id)
        .unwrap();
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some(hidden_id)
    );

    let mut terminal = Terminal::new(TestBackend::new(120, 35)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let rendered = buffer::joined(terminal.backend().buffer());
    assert!(rendered.contains("+8 more"), "{rendered:?}");
    let prefix = time_text(
        &app,
        &app.snapshot.events[0]
            .start
            .to_zoned_datetime(TimeZone::system()),
    );
    assert!(
        rendered.contains(&format!("{prefix} Dense ev")),
        "{rendered:?}"
    );
}

#[tokio::test]
async fn month_uses_display_width_truncation_and_clears_replaced_rows() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Month;
    app.snapshot.events[0].title = "Überprüfung 日本語 calendar title".into();
    let label = month_event_label(&app, &app.snapshot.events[0], app.active_date, false, 12);
    assert!(label.ends_with('…'), "{label:?}");
    assert!(
        label
            .chars()
            .map(|character| UnicodeWidthChar::width(character).unwrap_or(0))
            .sum::<usize>()
            <= 12
    );

    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(buffer::joined(terminal.backend().buffer()).contains('…'));
    app.snapshot.events.clear();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(
        !buffer::joined(terminal.backend().buffer()).contains("Überprüfung"),
        "a redraw with fewer rows must clear old month text"
    );
}

#[tokio::test]
async fn month_marks_multiday_continuations_without_repeating_titles() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Month;
    // The fixture day follows the real date. The first day of its month keeps all three days of
    // the event inside the grid.
    let start = app.active_date.first_of_month();
    app.active_date = start;
    {
        let event = &mut app.snapshot.events[0];
        event.id = "month-multiday".into();
        event.title = "Conference".into();
        event.all_day = true;
        event.all_day_start_date = Some(start);
        event.all_day_end_date_exclusive = Some(start + SignedDuration::from_hours(3 * 24));
    }
    let event = &app.snapshot.events[0];
    assert_eq!(
        month_event_label(&app, event, start, false, 30),
        "• Conference"
    );
    assert_eq!(
        month_event_label(
            &app,
            event,
            start + SignedDuration::from_hours(24),
            false,
            30
        ),
        "› Conference"
    );
    // A narrow cell keeps the bare marker.
    assert_eq!(
        month_event_label(
            &app,
            event,
            start + SignedDuration::from_hours(24),
            false,
            11
        ),
        "›"
    );

    let Some(CalendarHitGeometry::Month(geometry)) =
        calendar_hit_geometry(&app, Rect::new(0, 0, 120, 40))
    else {
        panic!("month geometry must be available");
    };
    assert_eq!(
        geometry
            .event_regions
            .iter()
            .filter(|region| region.event_id == "month-multiday")
            .count(),
        3
    );
}

#[tokio::test]
async fn month_cells_and_event_rows_stay_in_bounds_on_narrow_and_wide_terminals() {
    let mut app = dense_day_app(4, false).await;
    app.zoom = Zoom::Month;
    for (width, height) in [(80, 24), (180, 52)] {
        let area = Rect::new(0, 0, width, height);
        let Some(CalendarHitGeometry::Month(geometry)) = calendar_hit_geometry(&app, area) else {
            panic!("month geometry must fit {width}x{height}");
        };
        for region in &geometry.event_regions {
            let cell = geometry
                .cells
                .iter()
                .find(|cell| cell.rect.contains(region.rect.x, region.rect.y))
                .unwrap_or_else(|| panic!("{} escaped its month cell", region.event_id));
            assert!(
                region.rect.x.saturating_add(region.rect.width)
                    <= cell.rect.x.saturating_add(cell.rect.width)
                    && region.rect.y.saturating_add(region.rect.height)
                        <= cell.rect.y.saturating_add(cell.rect.height)
            );
        }
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(
            buffer::joined(terminal.backend().buffer())
                .contains(&app.active_date.day().to_string())
        );
    }
}

#[tokio::test]
async fn month_marks_today_and_a_visible_selected_occurrence_without_coloring_the_cell() {
    let mut app = dense_day_app(2, false).await;
    app.zoom = Zoom::Month;
    app.selected_event = 0;
    let area = Rect::new(0, 0, 120, 40);
    let Some(CalendarHitGeometry::Month(geometry)) = calendar_hit_geometry(&app, area) else {
        panic!("month geometry must be available");
    };
    let selected = geometry
        .event_regions
        .iter()
        .find(|region| region.event_id == "dense-0")
        .unwrap();
    let selected_color =
        calendar_color_of(&app.snapshot.calendars, &app.snapshot.events[0].calendar_id);
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let selected_cell = &terminal.backend().buffer()[(selected.rect.x, selected.rect.y)];
    assert_eq!(selected_cell.symbol(), "▶");
    assert_eq!(
        selected_cell.fg,
        crate::ui::theme::selected_color(selected_color)
    );

    let mut today_app = App::new(Config::default(), Snapshot::default());
    today_app.zoom = Zoom::Month;
    let today = crate::test_time::zoned(
        &crate::test_time::berlin(),
        date(2026, 10, 21).at(12, 0, 0, 0),
    );
    today_app.clock = Clock::Fixed(today.clone());
    today_app.active_date = today.date();
    let Some(CalendarHitGeometry::Month(today_geometry)) = calendar_hit_geometry(&today_app, area)
    else {
        panic!("month geometry must be available");
    };
    let today = today_geometry
        .cells
        .iter()
        .find(|cell| cell.date == today_app.active_date)
        .unwrap();
    terminal.draw(|frame| draw(frame, &today_app)).unwrap();
    let today_cell = &terminal.backend().buffer()[(today.rect.x + 1, today.rect.y + 1)];
    assert_eq!(today_cell.symbol(), "▶");
    // Today reverses the today color, so that color is the background in every terminal theme.
    assert_eq!(today_cell.fg, palette().today);
    assert!(today_cell.modifier.contains(Modifier::REVERSED));
}

#[tokio::test]
async fn month_tab_follows_the_display_order_of_the_active_cell() {
    let mut app = dense_day_app(3, false).await;
    app.zoom = Zoom::Month;
    let date = app.active_date;
    let next = date + 1.day();
    // The month cell shows multi-day first, then all-day, then timed.
    {
        let event = &mut app.snapshot.events[0];
        event.id = "month-timed".into();
        event.start = fixture_local_time(date, "08:00");
        event.end = fixture_local_time(date, "09:00");
    }
    {
        let event = &mut app.snapshot.events[1];
        event.id = "month-all-day".into();
        event.all_day = true;
        event.all_day_start_date = Some(date);
        event.all_day_end_date_exclusive = Some(next);
        event.start = fixture_local_time(date, "00:00");
        event.end = fixture_local_time(next, "00:00");
    }
    {
        let event = &mut app.snapshot.events[2];
        event.id = "month-over-midnight".into();
        event.start = fixture_local_time(date, "10:00");
        event.end = fixture_local_time(next, "10:00");
    }
    let Some(CalendarHitGeometry::Month(geometry)) =
        calendar_hit_geometry(&app, Rect::new(0, 0, 160, 60))
    else {
        panic!("month geometry must be available");
    };
    let cell = geometry
        .cells
        .iter()
        .find(|cell| cell.date == date)
        .unwrap();
    let displayed = geometry
        .event_regions
        .iter()
        .filter(|region| cell.rect.contains(region.rect.x, region.rect.y))
        .map(|region| region.event_id.clone())
        .collect::<Vec<_>>();
    assert_eq!(
        displayed,
        ["month-over-midnight", "month-all-day", "month-timed"]
    );

    app.selected_event = usize::MAX;
    let mut tabbed = Vec::new();
    for _ in 0..displayed.len() {
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        tabbed.push(app.selected_event_ref().unwrap().id.clone());
    }
    assert_eq!(tabbed, displayed, "Tab must follow the display order");

    let mut back_tabbed = Vec::new();
    for _ in 0..displayed.len() {
        app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT));
        back_tabbed.push(app.selected_event_ref().unwrap().id.clone());
    }
    let mut expected_back = displayed;
    expected_back.rotate_right(1);
    expected_back.reverse();
    assert_eq!(back_tabbed, expected_back, "BackTab must reverse it");
}

#[test]
fn month_renderer_marks_the_active_date_without_relying_on_color() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.zoom = Zoom::Month;
    app.active_date = date(2026, 9, 10);
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();

    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let rendered = buffer::joined(terminal.backend().buffer());
    assert!(rendered.contains("▶ 10"), "{rendered:?}");
}

#[tokio::test]
async fn weekend_cells_get_the_shade_under_their_glyphs() {
    let mut app = dense_day_app(1, true).await;
    app.zoom = Zoom::Month;
    let area = Rect::new(0, 0, 120, 40);
    let content = FrameLayout::new(area).body;
    let layout = day_grid_layout(&app, content).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let buffer = terminal.backend().buffer();
    let background_of = |weekday: Weekday| {
        let cell = layout
            .cells
            .iter()
            // Today has its own shade, so the test takes another day of that weekday.
            .find(|cell| {
                cell.in_month && cell.date.weekday() == weekday && cell.date != app.clock.today()
            })
            .unwrap();
        // The last content row of a cell holds no glyph, so it shows the plain shade.
        let row = cell.content.y + cell.content.height - 1;
        buffer[(cell.content.x + 1, row)].style().bg
    };
    assert_eq!(background_of(Weekday::Saturday), weekend_style().bg);
    assert_eq!(background_of(Weekday::Sunday), weekend_style().bg);
    assert_eq!(background_of(Weekday::Wednesday), Some(Color::Reset));
}

#[tokio::test]
async fn a_month_drag_paints_the_ghost_on_the_target_cell_and_not_at_the_start() {
    let mut app = dense_day_app(1, true).await;
    app.zoom = Zoom::Month;
    let start = app.active_date;
    let area = Rect::new(0, 0, 120, 40);
    let content = FrameLayout::new(area).body;
    let layout = day_grid_layout(&app, content).unwrap();
    // The last cell of the first week lies under the corner of the preview box.
    let cell = layout.cells[..7]
        .iter()
        .rev()
        .find(|cell| cell.date != start)
        .unwrap();
    let row = cell.event_row(0);
    assert!(app.start_drag_session(
        "dense-0".into(),
        CalendarHitTarget::ExistingEvent {
            event_id: "dense-0".into(),
        },
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::EmptyCalendarCell { date: cell.date }));

    let buffer = crate::ui::test_support::render_buffer(&mut app, 120, 40);
    let text = (row.x..row.right())
        .map(|x| buffer[(x, row.y)].symbol())
        .collect::<String>();
    assert!(text.starts_with("▷ Dense"), "{text}");
    let cell = &buffer[(row.x, row.y)];
    assert_eq!(Some(cell.fg), accent_style().fg);
    assert!(cell.modifier.contains(accent_style().add_modifier));

    assert!(app.update_drag_preview(CalendarHitTarget::EmptyCalendarCell { date: start }));
    let buffer = crate::ui::test_support::render_buffer(&mut app, 120, 40);
    let contents = buffer::joined(&buffer);
    assert!(!contents.contains('▷'), "{contents}");
}

#[tokio::test]
async fn a_timed_month_drag_paints_the_ghost_on_the_target_cell() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Month;
    let start = app.active_date;
    let area = Rect::new(0, 0, 120, 40);
    let content = FrameLayout::new(area).body;
    let layout = day_grid_layout(&app, content).unwrap();
    let cell = layout
        .cells
        .iter()
        .find(|cell| cell.in_month && cell.date != start && cell.content.height >= 2)
        .unwrap();
    let row = cell.event_row(0);
    assert!(app.start_drag_session(
        "dense-0".into(),
        CalendarHitTarget::ExistingEvent {
            event_id: "dense-0".into(),
        },
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::EmptyCalendarCell { date: cell.date }));

    let buffer = crate::ui::test_support::render_buffer(&mut app, 120, 40);
    let text = (row.x..row.right())
        .map(|x| buffer[(x, row.y)].symbol())
        .collect::<String>();
    assert!(text.starts_with("▷ Dense"), "{text}");
    assert_eq!(Some(buffer[(row.x, row.y)].fg), accent_style().fg);
}

/// Gives a timed event with a location on the active date of a dense app.
async fn located_app(zoom: Zoom, location: &str) -> App {
    let mut app = dense_day_app(1, false).await;
    app.zoom = zoom;
    let event = &mut app.snapshot.events[0];
    event.title = "Stand-up".into();
    event.location = location.into();
    app
}

#[tokio::test]
async fn a_timed_label_starts_with_the_time_and_an_all_day_label_with_a_bullet() {
    let mut app = located_app(Zoom::Month, "").await;
    let date = app.active_date;
    let time = time_text(
        &app,
        &app.snapshot.events[0]
            .start
            .to_zoned_datetime(app.clock.zone()),
    );
    let label = month_event_label(&app, &app.snapshot.events[0], date, false, 30);
    assert_eq!(label, format!("{time} Stand-up"));
    app.snapshot.events[0].all_day = true;
    app.snapshot.events[0].all_day_start_date = Some(date);
    app.snapshot.events[0].all_day_end_date_exclusive = Some(date + 1.day());
    let label = month_event_label(&app, &app.snapshot.events[0], date, false, 30);
    assert_eq!(label, "• Stand-up");
}

#[tokio::test]
async fn a_month_row_shows_no_location() {
    let app = located_app(Zoom::Month, "Room 4").await;
    let event = &app.snapshot.events[0];
    let colors = CalendarColors::new(&app.snapshot.calendars);
    let line = month_event_line(&app, event, app.active_date, false, 40, &colors);
    assert!(!line.to_string().contains("Room 4"), "{line}");
}

#[tokio::test]
async fn only_the_month_has_a_day_grid() {
    let mut app = dense_day_app(0, false).await;
    let content = FrameLayout::new(Rect::new(0, 0, 120, 40)).body;
    app.zoom = Zoom::Fortnight;
    assert!(day_grid_layout(&app, content).is_none());
    app.zoom = Zoom::Month;
    assert!(day_grid_layout(&app, content).is_some());
}

#[tokio::test]
async fn the_month_shows_its_name_as_a_block_and_only_its_own_days() {
    let mut app = crate::ui::test_support::fixed_berlin_app(|_| {}).await;
    app.zoom = Zoom::Month;
    let buffer = crate::ui::test_support::render_buffer(&mut app, 120, 40);
    let (x, y) = buffer::find(&buffer, " JANUARY 2026 ").expect("the month name shows on top");
    assert_eq!(y, 0);
    assert_eq!(buffer[(x, y)].fg, title_block_style().fg.unwrap());
    assert!(buffer[(x, y)].modifier.contains(Modifier::REVERSED));
    let Some(CalendarHitGeometry::Month(geometry)) =
        calendar_hit_geometry(&app, Rect::new(0, 0, 120, 40))
    else {
        panic!("month geometry must be available");
    };
    // January 2026 has five week rows from Monday, 29 December. Only its 31 days get a cell.
    assert_eq!(geometry.cells.len(), 31);
    assert!(geometry.cells.iter().all(|cell| cell.date.month() == 1));
    let rows = buffer::rows(&buffer);
    assert!(
        !rows
            .iter()
            .any(|row| row.contains("29 Dec") || row.contains("1 Feb"))
    );
    // The first row of the grid shows no date before the first of January. The day columns
    // start after the padding column and the week number column, at column 5.
    let first = geometry
        .cells
        .iter()
        .find(|cell| cell.date.day() == 1)
        .unwrap()
        .rect;
    let before = rows[usize::from(first.y) + 1]
        .chars()
        .take(usize::from(first.x))
        .skip(5)
        .collect::<String>();
    assert!(
        !before.chars().any(|glyph| glyph.is_ascii_digit()),
        "{before:?}"
    );
}

#[tokio::test]
async fn enter_in_an_overview_opens_the_seven_days_of_the_selected_day() {
    for zoom in [Zoom::Fortnight, Zoom::Month, Zoom::Year] {
        let mut app = crate::ui::test_support::fixed_berlin_app(|_| {}).await;
        app.zoom = zoom;
        let date = app.active_date + 3.days();
        app.active_date = date;
        crate::ui::test_support::press(&mut app, KeyCode::Enter);
        assert_eq!(app.zoom, Zoom::Days(7), "{zoom:?}");
        assert_eq!(app.active_date, date, "{zoom:?}");
        assert!(app.modal().is_none(), "{zoom:?}");
    }
}

#[tokio::test]
async fn the_drawn_overflow_row_follows_the_real_cell_height() {
    for (width, height) in [(80, 24), (120, 40)] {
        let mut app = dense_day_app(40, false).await;
        app.zoom = Zoom::Month;
        let area = Rect::new(0, 0, width, height);
        let content = FrameLayout::new(area).body;
        let layout = day_grid_layout(&app, content).expect("a day grid level");
        let cell = layout
            .cells
            .iter()
            .find(|cell| cell.date == app.active_date)
            .expect("the active date is in the grid");
        let (shown, hidden) = month_row_budget(40, cell.content.height);
        assert!(hidden > 0, "{width}x{height}");
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let position = buffer::find(terminal.backend().buffer(), &format!("+{hidden} more"));
        let expected = cell.event_row(shown);
        assert_eq!(position, Some((expected.x, expected.y)), "{width}x{height}");
    }
}

#[tokio::test]
async fn a_day_of_another_month_stays_empty() {
    let mut app = dense_day_app(0, false).await;
    app.config.week_start = "monday".into();
    // Sunday, November 1 ends a week that starts on Monday, October 26.
    app.active_date = date(2026, 11, 1);
    app.zoom = Zoom::Month;
    {
        let area = Rect::new(0, 0, 120, 40);
        let content = FrameLayout::new(area).body;
        let layout = day_grid_layout(&app, content).unwrap();
        let cell = layout
            .cells
            .iter()
            .find(|cell| cell.date == date(2026, 10, 27))
            .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        // The cell has no date header, no shade and no events.
        let buffer = terminal.backend().buffer();
        let header = (cell.content.x..cell.content.right())
            .map(|x| buffer[(x, cell.content.y)].symbol())
            .collect::<String>();
        assert!(header.trim().is_empty(), "{header:?}");
        assert!(!cell.in_month);
    }
}

#[tokio::test]
async fn the_month_grid_has_junctions_and_a_today_shade() {
    let mut app = crate::ui::test_support::fixed_berlin_app(Vec::clear).await;
    app.zoom = Zoom::Month;
    let buffer = crate::ui::test_support::render_buffer(&mut app, 120, 40);
    let content = FrameLayout::new(Rect::new(0, 0, 120, 40)).body;
    let layout = day_grid_layout(&app, content).unwrap();
    let cells = &layout.cells;
    let (first, last) = (cells[0].rect, cells[cells.len() - 1].rect);
    let (right, bottom) = (last.x + last.width, last.y + last.height);
    let symbol = |x: u16, y: u16| buffer[(x, y)].symbol().to_owned();
    // The four corners, a junction on each edge and one inside.
    assert_eq!(symbol(first.x, first.y), "┌");
    assert_eq!(symbol(right, first.y), "┐");
    assert_eq!(symbol(first.x, bottom), "└");
    assert_eq!(symbol(right, bottom), "┘");
    assert_eq!(symbol(cells[1].rect.x, first.y), "┬");
    assert_eq!(symbol(first.x, cells[7].rect.y), "├");
    assert_eq!(symbol(right, cells[7].rect.y), "┤");
    assert_eq!(symbol(cells[1].rect.x, bottom), "┴");
    assert_eq!(symbol(cells[8].rect.x, cells[8].rect.y), "┼");
    assert_eq!(symbol(right, first.y + 1), "│");
    assert_eq!(symbol(first.x + 1, bottom), "─");

    // The cell of today gets the today shade. Its grid lines keep the muted color.
    let today = cells
        .iter()
        .find(|cell| cell.date == app.clock.today())
        .unwrap()
        .rect;
    assert_eq!(buffer[(today.x, today.y)].fg, palette().border_muted);
    assert_eq!(buffer[(today.x + 1, today.y)].fg, palette().border_muted);
    // The content of today gets the today shade.
    assert_eq!(buffer[(today.x + 2, today.y + 2)].bg, palette().today_shade);
}

/// Draws the Month of the fixture day into a `width` x `height` terminal without a zoom fit.
async fn small_month(width: u16, height: u16) -> (App, ratatui::buffer::Buffer) {
    let mut app = crate::ui::test_support::fixed_berlin_app(|_| {}).await;
    app.zoom = Zoom::Month;
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let buffer = terminal.backend().buffer().clone();
    (app, buffer)
}

#[tokio::test]
async fn a_collapsed_cell_shows_the_day_on_its_grid_line_and_marks_today() {
    // Twelve rows leave one row for each week: the grid line of the cell.
    let (app, buffer) = small_month(120, 12).await;
    let Some(CalendarHitGeometry::Month(geometry)) =
        calendar_hit_geometry(&app, Rect::new(0, 0, 120, 12))
    else {
        panic!("month geometry must be available");
    };
    let cell_text = |date: Date| {
        let rect = geometry
            .cells
            .iter()
            .find(|cell| cell.date == date)
            .unwrap()
            .rect;
        assert_eq!(rect.height, 1);
        let text = (rect.x..rect.x + rect.width)
            .map(|x| buffer[(x, rect.y)].symbol())
            .collect::<String>();
        (
            text,
            buffer[(rect.x, rect.y)].clone(),
            buffer[(rect.x + rect.width - 1, rect.y)].clone(),
        )
    };
    let today = app.clock.today();
    let (text, first, last) = cell_text(today);
    assert!(text.starts_with("▶14 +"), "{text:?}");
    assert_eq!(first.fg, palette().today);
    assert!(first.modifier.contains(Modifier::REVERSED));
    // The rest of the row keeps the grid line in its muted color.
    assert_eq!((last.symbol(), last.fg), ("─", palette().border_muted));
    let (text, first, _) = cell_text(today + 7.days());
    assert!(text.starts_with(" 21"), "{text:?}");
    assert_eq!(first.fg, palette().text);
}

#[tokio::test]
async fn a_month_without_room_for_the_grid_says_so() {
    let (_, buffer) = small_month(120, 8).await;
    let text = buffer::joined(&buffer);
    assert!(text.contains("The day grid needs more space"), "{text}");
}

#[test]
fn a_timed_interval_that_ends_at_midnight_stays_on_its_day() {
    let jan_14 = date(2026, 1, 14);
    let start = fixture_local_utc("2026-01-14 22:00");
    let midnight = fixture_local_utc("2026-01-15 00:00");
    assert_eq!(
        timed_date_range(&TimeZone::system(), start, midnight),
        (jan_14, jan_14 + SignedDuration::from_hours(24))
    );
    // One minute after midnight reaches the next day.
    assert_eq!(
        timed_date_range(
            &TimeZone::system(),
            start,
            midnight + SignedDuration::from_mins(1)
        ),
        (jan_14, jan_14 + SignedDuration::from_hours(2 * 24))
    );
    // An empty interval at midnight stays on the day of its start.
    assert_eq!(
        timed_date_range(&TimeZone::system(), midnight, midnight),
        (
            jan_14 + SignedDuration::from_hours(24),
            jan_14 + SignedDuration::from_hours(2 * 24)
        )
    );
}

#[test]
fn a_grid_without_cells_paints_no_lines() {
    let layout = DayGridLayout {
        start: date(2026, 1, 1),
        title: Rect::default(),
        weekday_y: 0,
        week_number_column: Rect::default(),
        day_columns: Vec::new(),
        cells: Vec::new(),
    };
    let mut terminal = Terminal::new(TestBackend::new(20, 5)).unwrap();
    terminal
        .draw(|frame| draw_grid_lines(frame, &layout))
        .unwrap();
    assert_eq!(buffer::joined(terminal.backend().buffer()).trim(), "");
}

#[tokio::test]
async fn the_selected_day_of_the_month_takes_the_accent() {
    let mut app = crate::ui::test_support::fixed_berlin_app(|_| {}).await;
    app.zoom = Zoom::Month;
    app.active_date += SignedDuration::from_hours(24);
    let buffer = crate::ui::test_support::render_buffer(&mut app, 120, 40);
    let (x, y) = buffer::find(&buffer, &app.active_date.strftime("▶ %-d").to_string())
        .expect("the selected day shows its marker");
    assert_eq!(buffer[(x, y)].bg, tuilibr::frame::accent());
    assert_eq!(buffer[(x, y)].fg, Color::Black);
}

#[test]
fn a_timed_interval_that_ends_at_a_gap_day_start_stays_on_its_day() {
    // Chile skips 2026-09-06 00:00: 20:00 (UTC-4) to the day start at 01:00 (UTC-3).
    let saturday = date(2026, 9, 5);
    assert_eq!(
        timed_date_range(
            &santiago(),
            utc(2026, 9, 6, 0, 0, 0),
            utc(2026, 9, 6, 4, 0, 0)
        ),
        (saturday, date(2026, 9, 6))
    );
}
