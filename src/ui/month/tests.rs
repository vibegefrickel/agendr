use super::*;
use crate::layout::FrameLayout;
use crate::ui::calendar_colors::calendar_color_of;
use crate::{
    app::Clock,
    config::Config,
    hit_test::{CalendarHitGeometry, CalendarHitTarget},
    model::Snapshot,
    ui::{
        calendar_hit_geometry, draw,
        test_support::{dense_day_app, fixture_local_time, rendered},
    },
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend, style::Color};
use unicode_width::UnicodeWidthChar;

#[tokio::test]
async fn a_sunday_week_row_shows_the_iso_week_of_its_monday() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Month;
    app.config.week_start = "sunday".into();
    // November 1, 2026 is a Sunday. Monday, November 2 is in ISO week 45.
    app.active_date = NaiveDate::from_ymd_opt(2026, 11, 15).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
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
    let contents = rendered(&terminal);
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
    let rendered = rendered(&terminal);
    assert!(rendered.contains("+8 more"), "{rendered:?}");
    let prefix = time_text(
        &app,
        &app.snapshot.events[0]
            .start
            .with_timezone(&ClockZone::Machine),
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
    assert!(rendered(&terminal).contains('…'));
    app.snapshot.events.clear();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(
        !rendered(&terminal).contains("Überprüfung"),
        "a redraw with fewer rows must clear old month text"
    );
}

#[tokio::test]
async fn month_marks_multiday_continuations_without_repeating_titles() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Month;
    let start = app.active_date;
    {
        let event = &mut app.snapshot.events[0];
        event.id = "month-multiday".into();
        event.title = "Conference".into();
        event.all_day = true;
        event.all_day_start_date = Some(start);
        event.all_day_end_date_exclusive = Some(start + Duration::days(3));
    }
    let event = &app.snapshot.events[0];
    assert_eq!(
        month_event_label(&app, event, start, false, 30),
        "• Conference"
    );
    assert_eq!(
        month_event_label(&app, event, start + Duration::days(1), false, 30),
        "› Conference"
    );
    // A narrow cell keeps the bare marker.
    assert_eq!(
        month_event_label(&app, event, start + Duration::days(1), false, 11),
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
        assert!(rendered(&terminal).contains(&app.active_date.day().to_string()));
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
    assert_eq!(selected_cell.fg, selected_color);

    let mut today_app = App::new(Config::default(), Snapshot::default());
    today_app.zoom = Zoom::Month;
    today_app.active_date = Clock::System.today();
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
    // Today reverses the accent, so the accent is the background in every terminal theme.
    assert_eq!(today_cell.fg, palette().accent);
    assert!(today_cell.modifier.contains(Modifier::REVERSED));
}

#[tokio::test]
async fn month_tab_follows_the_display_order_of_the_active_cell() {
    let mut app = dense_day_app(3, false).await;
    app.zoom = Zoom::Month;
    let date = app.active_date;
    let next = date + Duration::days(1);
    // The visible order is by start: all-day, timed, over midnight.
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
    app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();

    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let rendered = terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect::<String>();
    assert!(rendered.contains("▶ 10"), "{rendered:?}");
}

#[tokio::test]
async fn weekend_cells_get_the_shade_under_their_glyphs() {
    let mut app = dense_day_app(1, true).await;
    app.zoom = Zoom::Month;
    let area = Rect::new(0, 0, 120, 40);
    let content = FrameLayout::new(area, app.sidebar_visible).content;
    let layout = day_grid_layout(&app, content).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let buffer = terminal.backend().buffer();
    let background_of = |weekday: chrono::Weekday| {
        let cell = layout
            .cells
            .iter()
            .find(|cell| cell.date.weekday() == weekday)
            .unwrap();
        // The last content row of a cell holds no glyph, so it shows the plain shade.
        let row = cell.content.y + cell.content.height - 1;
        buffer[(cell.content.x + 1, row)].style().bg
    };
    assert_eq!(background_of(chrono::Weekday::Sat), weekend_style().bg);
    assert_eq!(background_of(chrono::Weekday::Sun), weekend_style().bg);
    assert_eq!(background_of(chrono::Weekday::Wed), Some(Color::Reset));
}

#[tokio::test]
async fn a_month_drag_paints_the_ghost_on_the_target_cell_and_not_at_the_start() {
    let mut app = dense_day_app(1, true).await;
    app.zoom = Zoom::Month;
    let start = app.active_date;
    let area = Rect::new(0, 0, 120, 40);
    let content = FrameLayout::new(area, app.sidebar_visible).content;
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
    let contents = buffer
        .content
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect::<String>();
    assert!(!contents.contains('▷'), "{contents}");
}

#[tokio::test]
async fn a_timed_month_drag_paints_the_ghost_on_the_target_cell() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Month;
    let start = app.active_date;
    let area = Rect::new(0, 0, 120, 40);
    let content = FrameLayout::new(area, app.sidebar_visible).content;
    let layout = day_grid_layout(&app, content).unwrap();
    let cell = layout
        .cells
        .iter()
        .find(|cell| cell.date != start && cell.content.height >= 2)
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
            .with_timezone(&app.clock.zone()),
    );
    let label = month_event_label(&app, &app.snapshot.events[0], date, false, 30);
    assert_eq!(label, format!("{time} Stand-up"));
    app.snapshot.events[0].all_day = true;
    app.snapshot.events[0].all_day_start_date = Some(date);
    app.snapshot.events[0].all_day_end_date_exclusive = Some(date + Duration::days(1));
    let label = month_event_label(&app, &app.snapshot.events[0], date, false, 30);
    assert_eq!(label, "• Stand-up");
}

#[tokio::test]
async fn only_the_fortnight_shows_a_location_and_only_with_room() {
    let fortnight = located_app(Zoom::Fortnight, "Room 4").await;
    let event = &fortnight.snapshot.events[0];
    let label = month_event_label(&fortnight, event, fortnight.active_date, false, 40);
    assert_eq!(
        location_suffix(&fortnight, event, &label, 40).as_deref(),
        Some(" Room 4")
    );
    // Label is 14 columns wide. A width of 22 leaves 7 columns after the gap.
    assert_eq!(location_suffix(&fortnight, event, &label, 22), None);
    assert!(location_suffix(&fortnight, event, &label, 23).is_some());
    let month = located_app(Zoom::Month, "Room 4").await;
    let event = &month.snapshot.events[0];
    assert_eq!(location_suffix(&month, event, &label, 40), None);
    let empty = located_app(Zoom::Fortnight, "  ").await;
    assert_eq!(
        location_suffix(&empty, &empty.snapshot.events[0], &label, 40),
        None
    );
}

#[tokio::test]
async fn the_fortnight_has_no_padding_cells_and_the_month_mutes_other_months() {
    let mut app = dense_day_app(0, false).await;
    app.active_date = NaiveDate::from_ymd_opt(2026, 11, 5).unwrap();
    let other_month = NaiveDate::from_ymd_opt(2026, 10, 30).unwrap();
    app.zoom = Zoom::Fortnight;
    assert!(cell_in_window(&app, other_month));
    app.zoom = Zoom::Month;
    assert!(!cell_in_window(&app, other_month));
    assert!(cell_in_window(&app, app.active_date));
}

#[test]
fn the_month_name_shows_on_the_first_day_and_in_the_first_cell() {
    let start = NaiveDate::from_ymd_opt(2026, 1, 12).unwrap();
    let day = |day| NaiveDate::from_ymd_opt(2026, 1, day).unwrap();
    assert_eq!(date_text(start, start), "12 Jan");
    assert_eq!(date_text(day(13), start), "13");
    assert_eq!(
        date_text(NaiveDate::from_ymd_opt(2026, 2, 1).unwrap(), start),
        "1 Feb"
    );
}

#[tokio::test]
async fn a_fortnight_cell_shows_the_time_the_location_and_the_overflow_row() {
    let mut app = dense_day_app(12, false).await;
    app.zoom = Zoom::Fortnight;
    for event in &mut app.snapshot.events {
        event.title = "Sync".into();
        event.location = "Room 4".into();
    }
    let mut terminal = Terminal::new(TestBackend::new(200, 30)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    assert!(contents.contains("Room 4"), "{contents}");
    assert!(contents.contains("more"), "{contents}");
    assert!(contents.contains("Sync Room 4"), "{contents}");
}

/// Gives the position of the first match of `needle` in the drawn buffer.
fn find_text(terminal: &Terminal<TestBackend>, needle: &str) -> Option<(u16, u16)> {
    let buffer = terminal.backend().buffer();
    (0..buffer.area.height).find_map(|y| {
        let symbols = (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol().to_owned())
            .collect::<Vec<_>>();
        let needle_length = needle.chars().count();
        (0..symbols.len().saturating_sub(needle_length - 1))
            .find(|&x| symbols[x..x + needle_length].concat() == needle)
            .map(|x| (u16::try_from(x).unwrap_or(0), y))
    })
}

#[tokio::test]
async fn the_drawn_overflow_row_follows_the_real_cell_height_at_both_levels() {
    for (zoom, width, height) in [
        (Zoom::Fortnight, 80, 24),
        (Zoom::Fortnight, 120, 40),
        (Zoom::Month, 80, 24),
        (Zoom::Month, 120, 40),
    ] {
        let mut app = dense_day_app(40, false).await;
        app.zoom = zoom;
        let area = Rect::new(0, 0, width, height);
        let content = FrameLayout::new(area, app.sidebar_visible).content;
        let layout = day_grid_layout(&app, content).expect("a day grid level");
        let cell = layout
            .cells
            .iter()
            .find(|cell| cell.date == app.active_date)
            .expect("the active date is in the grid");
        let (shown, hidden) = month_row_budget(40, cell.content.height);
        assert!(hidden > 0, "{zoom:?} {width}x{height}");
        let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let position = find_text(&terminal, &format!("+{hidden} more"));
        let expected = cell.event_row(shown);
        assert_eq!(
            position,
            Some((expected.x, expected.y)),
            "{zoom:?} {width}x{height}"
        );
    }
}

#[tokio::test]
async fn the_date_color_follows_the_padding_rule_of_the_level() {
    let mut app = dense_day_app(0, false).await;
    app.config.week_start = "monday".into();
    // Sunday, November 1 ends a week that starts on Monday, October 26.
    app.active_date = NaiveDate::from_ymd_opt(2026, 11, 1).unwrap();
    for (zoom, expected) in [
        (Zoom::Fortnight, palette().text),
        (Zoom::Month, palette().muted),
    ] {
        app.zoom = zoom;
        let area = Rect::new(0, 0, 120, 40);
        let content = FrameLayout::new(area, app.sidebar_visible).content;
        let layout = day_grid_layout(&app, content).unwrap();
        let cell = layout
            .cells
            .iter()
            .find(|cell| cell.date == NaiveDate::from_ymd_opt(2026, 10, 27).unwrap())
            .unwrap();
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        // The header is a marker, a space and the day number.
        let style = terminal.backend().buffer()[(cell.content.x + 2, cell.content.y)].style();
        assert_eq!(style.fg, Some(expected), "{zoom:?}");
    }
}

#[tokio::test]
async fn a_selected_row_keeps_its_highlight_over_the_location() {
    let mut app = located_app(Zoom::Fortnight, "Room 4").await;
    assert!(app.selected_event_ref().is_some());
    let mut terminal = Terminal::new(TestBackend::new(200, 30)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let (x, y) = find_text(&terminal, "Room 4").expect("the location is drawn");
    let buffer = terminal.backend().buffer();
    let (_, title_y) = find_text(&terminal, "Stand-up").unwrap();
    assert_eq!(title_y, y);
    let (title_x, _) = find_text(&terminal, "Stand-up").unwrap();
    let title_style = buffer[(title_x, y)].style();
    let location_style = buffer[(x, y)].style();
    assert_eq!(location_style.fg, title_style.fg);
    assert_eq!(location_style.bg, title_style.bg);
    assert_eq!(location_style.add_modifier, title_style.add_modifier);

    // An unselected row mutes the location.
    app.snapshot.events.push(app.snapshot.events[0].clone());
    app.snapshot.events[1].id = "other".into();
    app.snapshot.events[1].title = "Other".into();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let (other_x, other_y) = find_text(&terminal, "Other").unwrap();
    let rest = terminal.backend().buffer()[(other_x + 8, other_y)].style();
    assert_eq!(rest.fg, Some(palette().muted));
}
