use super::events::{box_inner, run_label};
use super::*;
use crate::layout::{timeline_runs, timeline_segments};
use crate::ui::calendar_colors::calendar_color_of;
use crate::ui::text::fit_label_lines;
use crate::{
    app::{ClockZone, Zoom},
    backend::CalendarBackend,
    config::Config,
    hit_test::{CalendarHitGeometry, CalendarHitTarget},
    layout::item_for_day_in,
    model::{AuthorizationStatus, Snapshot},
    ui::{
        calendar_hit_geometry, draw,
        test_support::{august_27_mixed_event_app, dense_day_app, fixture_local_utc, rendered},
    },
};
use chrono::{Duration, NaiveDate, Utc};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend, style::Color};

#[tokio::test]
async fn weekend_columns_get_the_shade_from_the_header_to_the_last_grid_row() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Days(7);
    // A Monday start puts the weekend into the last two columns.
    app.active_date = NaiveDate::from_ymd_opt(2026, 11, 2).unwrap();
    let area = Rect::new(0, 0, 120, 40);
    let Some(CalendarHitGeometry::Week(geometry)) = calendar_hit_geometry(&app, area) else {
        panic!("week geometry must be available");
    };
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let buffer = terminal.backend().buffer();
    let background_of = |day_index: usize, y: u16| {
        let column = geometry.day_columns[day_index].rect;
        buffer[(column.x + column.width - 1, y)].style().bg
    };
    let header_y = geometry.day_columns[0].rect.y;
    let last_grid_y = geometry.timed_area.y + geometry.timed_area.height - 1;
    for day_index in [5, 6] {
        assert_eq!(background_of(day_index, header_y), weekend_style().bg);
        assert_eq!(background_of(day_index, last_grid_y), weekend_style().bg);
    }
    assert_eq!(background_of(0, header_y), Some(Color::Reset));
    assert_eq!(background_of(4, last_grid_y), Some(Color::Reset));
}

#[tokio::test]
async fn timeline_reports_all_day_overflow_instead_of_hiding_lanes() {
    let mut app = dense_day_app(8, true).await;
    app.zoom = Zoom::Days(1);
    assert_eq!(app.visible_events().len(), 8);

    let mut terminal = Terminal::new(TestBackend::new(120, 11)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(rendered(&terminal).contains("more"));
}

#[tokio::test]
async fn timeline_paints_short_events_after_a_multiday_timed_background() {
    let mut app = dense_day_app(7, false).await;
    let day = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
    let schedule = [
        ("2026-08-16 00:00", "2026-08-31 23:59"),
        ("2026-08-27 08:00", "2026-08-27 09:00"),
        ("2026-08-27 08:30", "2026-08-27 10:00"),
        ("2026-08-27 10:00", "2026-08-27 11:00"),
        ("2026-08-27 12:30", "2026-08-27 14:00"),
        ("2026-08-27 13:00", "2026-08-27 15:00"),
        ("2026-08-27 15:00", "2026-08-27 16:00"),
    ];
    for (event, (start, end)) in app.snapshot.events.iter_mut().zip(schedule) {
        event.start = fixture_local_utc(start);
        event.end = fixture_local_utc(end);
    }
    app.snapshot.events[0].id = "multiday-background".into();
    app.active_date = day;
    app.zoom = Zoom::Days(1);

    let Some(CalendarHitGeometry::Day(geometry)) =
        calendar_hit_geometry(&app, Rect::new(0, 0, 120, 60))
    else {
        panic!("day geometry must be available");
    };
    let timed_regions = geometry
        .event_regions
        .iter()
        .filter(|region| {
            region.event_id == "multiday-background" || region.event_id.starts_with("dense-")
        })
        .collect::<Vec<_>>();

    assert_eq!(
        timed_regions
            .iter()
            .map(|region| region.event_id.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        7
    );
    assert!(
        timed_regions
            .iter()
            .any(|region| region.event_id == "multiday-background")
    );
    assert!(timed_regions.iter().all(|region| {
        region.rect.width > 0
            && region.rect.height > 0
            && region.rect.x >= geometry.timed_area.x
            && region.rect.x.saturating_add(region.rect.width)
                <= geometry
                    .timed_area
                    .x
                    .saturating_add(geometry.timed_area.width)
            && region.rect.y >= geometry.timed_area.y
            && region.rect.y.saturating_add(region.rect.height)
                <= geometry
                    .timed_area
                    .y
                    .saturating_add(geometry.timed_area.height)
    }));
}

#[tokio::test]
async fn one_row_timeline_events_keep_an_identifying_label() {
    let mut app = dense_day_app(2, false).await;
    let day = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
    app.snapshot.events[0].start = fixture_local_utc("2026-08-16 00:00");
    app.snapshot.events[0].end = fixture_local_utc("2026-08-31 23:59");
    app.snapshot.events[1].start = fixture_local_utc("2026-08-27 09:45");
    app.snapshot.events[1].end = fixture_local_utc("2026-08-27 10:00");
    app.active_date = day;
    app.zoom = Zoom::Days(1);

    let mut terminal = Terminal::new(TestBackend::new(120, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(
        rendered(&terminal).contains("▌Dense event 1"),
        "{}",
        rendered(&terminal)
    );
}

async fn two_long_events_app() -> App {
    let mut app = dense_day_app(2, false).await;
    for (index, event) in app.snapshot.events.iter_mut().enumerate() {
        event.title = format!("Marathon {index}");
        event.start = fixture_local_utc("2026-08-27 08:00");
        event.end = fixture_local_utc("2026-08-27 16:00");
    }
    app.active_date = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
    app.zoom = Zoom::Days(1);
    app
}

#[tokio::test]
async fn long_events_with_the_same_start_keep_their_own_labels() {
    let app = two_long_events_app().await;
    let mut terminal = Terminal::new(TestBackend::new(120, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    assert!(contents.contains("Marathon 0"), "{contents}");
    assert!(contents.contains("Marathon 1"), "{contents}");
}

#[tokio::test]
async fn a_long_event_answers_in_its_whole_box_and_not_below_it() {
    let app = two_long_events_app().await;
    let Some(CalendarHitGeometry::Day(geometry)) =
        calendar_hit_geometry(&app, Rect::new(0, 0, 120, 60))
    else {
        panic!("day geometry must be available");
    };
    let regions = &geometry.event_regions;
    // The two boxes share the width. The right box belongs to the second marathon.
    let column = geometry.day_columns[0].rect;
    let x = column.x + column.width - 1;
    let top = regions.iter().map(|region| region.rect.y).min().unwrap();
    let bottom = regions
        .iter()
        .map(|region| region.rect.y + region.rect.height)
        .max()
        .unwrap();
    assert!(matches!(
        geometry.hit_test(x, top + 2),
        CalendarHitTarget::ExistingEvent { event_id } if event_id == app.snapshot.events[1].id
    ));
    assert!(matches!(
        geometry.hit_test(x, bottom),
        CalendarHitTarget::TimedSlot { .. }
    ));
}

#[tokio::test]
async fn the_timeline_corner_shows_the_iso_week_of_the_first_day() {
    let mut app = august_27_mixed_event_app().await;
    // August 27, 2026 is a Thursday in ISO week 35.
    app.zoom = Zoom::Days(1);
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    assert!(contents.contains("W35"), "{contents}");

    app.zoom = Zoom::Days(7);
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    assert!(contents.contains("W35"), "{contents}");
}

#[tokio::test]
async fn a_rolling_week_shows_the_iso_week_of_its_fourth_day() {
    let mut app = august_27_mixed_event_app().await;
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    // Both windows hold mostly days of ISO week 45, which starts on Monday, November 2, 2026.
    for (week_start, first_day) in [("monday", (2026, 10, 31)), ("sunday", (2026, 11, 1))] {
        app.config.week_start = week_start.into();
        app.zoom = Zoom::Days(7);
        app.active_date = NaiveDate::from_ymd_opt(first_day.0, first_day.1, first_day.2).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(rendered(&terminal).contains("W45"), "{week_start}");
    }
    app.zoom = Zoom::Days(1);
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(rendered(&terminal).contains("W44"));
}

#[tokio::test]
async fn day_timeline_writes_short_event_labels_into_the_final_buffer() {
    let mut app = august_27_mixed_event_app().await;
    app.zoom = Zoom::Days(1);
    assert_eq!(app.visible_events().len(), 8);

    let mut terminal = Terminal::new(TestBackend::new(160, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    for title in ["NAS", "Dev Stand-up", "Service Review"] {
        assert!(
            contents.contains(title),
            "short event label {title:?} was erased from the final buffer: {contents:?}"
        );
    }
}

#[tokio::test]
async fn selected_timeline_events_keep_calendar_color_and_use_the_hit_test_identity() {
    let mut app = august_27_mixed_event_app().await;
    app.zoom = Zoom::Days(1);
    crate::ui::test_support::pin_half_hour_rows(&mut app);
    let area = Rect::new(0, 0, 160, 60);
    let Some(CalendarHitGeometry::Day(geometry)) = calendar_hit_geometry(&app, area) else {
        panic!("day geometry must be available");
    };
    let nas = app
        .visible_events()
        .iter()
        .find(|event| event.title == "NAS Backup Disk Check Run 1")
        .map(|event| (event.id.clone(), event.calendar_id.clone()))
        .unwrap();
    let nas_region = geometry
        .event_regions
        .iter()
        .find(|region| region.event_id == nas.0)
        .unwrap();
    let CalendarHitTarget::ExistingEvent { event_id } =
        geometry.hit_test(nas_region.rect.x, nas_region.rect.y)
    else {
        panic!("NAS region must hit NAS");
    };
    app.selected_event = app
        .visible_events()
        .iter()
        .position(|event| event.id == event_id)
        .unwrap();
    let nas_color = calendar_color_of(&app.snapshot.calendars, &nas.1);

    let mut terminal = Terminal::new(TestBackend::new(160, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    assert!(
        contents.contains("▶ NAS Backup Disk Check Run 1"),
        "{contents:?}"
    );
    assert!(contents.contains("▌Dev Stand-up"), "{contents:?}");
    let cell = &terminal.backend().buffer()[(nas_region.rect.x + 1, nas_region.rect.y)];
    assert_eq!(cell.symbol(), "▶");
    assert_eq!(cell.fg, nas_color, "selection must retain calendar color");
    assert!(cell.modifier.contains(Modifier::REVERSED));

    for (title, marker) in [
        ("Children - Music", "▶ Children - Music"),
        ("Maria Fieldstone-Vacation", "▶ Maria Fieldstone-Vacation"),
        ("Sommerferien", "▶ Sommerferien"),
    ] {
        let event_id = app
            .visible_events()
            .iter()
            .find(|event| event.title == title)
            .map(|event| event.id.clone())
            .unwrap();
        app.selected_event = app
            .visible_events()
            .iter()
            .position(|candidate| candidate.id == event_id)
            .unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(
            rendered(&terminal).contains(marker),
            "selected {title:?} needs an explicit marker"
        );
    }
}

#[test]
fn a_run_label_marks_the_selection_or_a_start_above_the_view() {
    assert_eq!(run_label("Review", false, false), "Review");
    assert_eq!(run_label("Review", true, false), "▶ Review");
    assert_eq!(run_label("Review", false, true), "↑ Review");
    assert_eq!(run_label("Review", true, true), "▶ Review");
}

#[test]
fn a_label_wraps_into_the_rows_of_its_box_and_ends_with_an_ellipsis_when_it_does_not_fit() {
    assert_eq!(
        fit_label_lines("Service Review: Tickets in Jira", 10, 4),
        vec!["Service", "Review:", "Tickets in", "Jira"]
    );
    assert_eq!(
        fit_label_lines("Service Review: Tickets in Jira", 10, 2),
        vec!["Service", "Review: T…"]
    );
    assert_eq!(fit_label_lines("Dev Stand-up", 20, 1), vec!["Dev Stand-up"]);
    assert!(fit_label_lines("Dev Stand-up", 0, 1).is_empty());
    assert!(fit_label_lines("Dev Stand-up", 20, 0).is_empty());
}

#[test]
fn a_box_keeps_one_column_for_each_edge() {
    assert_eq!(box_inner(Rect::new(5, 2, 10, 3)), Rect::new(6, 2, 8, 3));
    assert_eq!(box_inner(Rect::new(5, 2, 1, 3)), Rect::new(6, 2, 0, 3));
}

#[tokio::test]
async fn week_view_compacts_labels_without_crossing_day_columns_or_losing_hits() {
    let mut app = august_27_mixed_event_app().await;
    app.zoom = Zoom::Days(7);
    // The labels of this test expect a viewport that starts at 07:00.
    app.timeline_start_minute = 7 * 60;
    let selected_id = app
        .visible_events()
        .iter()
        .find(|event| event.title == "NAS Backup Disk Check Run 1")
        .map(|event| event.id.clone())
        .unwrap();
    app.selected_event = app
        .visible_events()
        .iter()
        .position(|event| event.id == selected_id)
        .unwrap();
    let selected_color = app
        .visible_events()
        .iter()
        .find(|event| event.id == selected_id)
        .map(|event| calendar_color_of(&app.snapshot.calendars, &event.calendar_id))
        .unwrap();

    for width in [200, 160, 120, 100, 80] {
        let area = Rect::new(0, 0, width, 40);
        let Some(CalendarHitGeometry::Week(geometry)) = calendar_hit_geometry(&app, area) else {
            panic!("week geometry must fit at width {width}");
        };
        for region in &geometry.event_regions {
            let column = geometry
                .day_columns
                .iter()
                .find(|column| {
                    region.rect.x >= column.rect.x
                        && region.rect.x.saturating_add(region.rect.width)
                            <= column.rect.x.saturating_add(column.rect.width)
                })
                .unwrap_or_else(|| {
                    panic!("{} escaped a day column at width {width}", region.event_id)
                });
            assert!(column.rect.contains(region.rect.x, region.rect.y));
        }
        let nas_region = geometry
            .event_regions
            .iter()
            .find(|region| region.event_id == selected_id)
            .unwrap();
        assert!(matches!(
            &geometry.hit_test(nas_region.rect.x, nas_region.rect.y),
            CalendarHitTarget::ExistingEvent { event_id } if event_id == &selected_id
        ));

        let mut terminal = Terminal::new(TestBackend::new(width, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        assert!(
            contents.contains('▶'),
            "selected marker missing at width {width}: {contents:?}"
        );
        let selected_cell =
            &terminal.backend().buffer()[(nas_region.rect.x + 1, nas_region.rect.y)];
        assert_eq!(selected_cell.symbol(), "▶");
        assert_eq!(selected_cell.fg, selected_color);
        assert!(
            !contents.contains("│1") && !contents.contains("│2"),
            "Week must not expose internal long-event lane numbers: {contents:?}"
        );
        assert!(
            !contents.contains("..."),
            "Week must not emit long-event continuation artifacts: {contents:?}"
        );
        assert!(
            !contents.contains("Dev Stand-upisk Check Run 1"),
            "stale label suffix at width {width}: {contents:?}"
        );
        assert!(
            contents.contains("Maria"),
            "Week needs a discoverable long-event annotation at width {width}: {contents:?}"
        );

        let maria_id = app
            .visible_events()
            .iter()
            .find(|event| event.title == "Maria Fieldstone-Vacation")
            .map(|event| event.id.as_str())
            .unwrap();
        let maria_rows = geometry
            .event_regions
            .iter()
            .filter(|region| region.event_id == maria_id)
            .collect::<Vec<_>>();
        let top_row = maria_rows.iter().map(|region| region.rect.y).min().unwrap();
        for region in maria_rows
            .into_iter()
            .filter(|region| region.rect.y > top_row)
        {
            let symbol = terminal.backend().buffer()[(region.rect.x, region.rect.y)].symbol();
            assert!(
                !matches!(symbol, "│" | "┌" | "└" | "↓"),
                "Week long events must not paint vertical rails: {contents:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_long_event_paints_a_full_box_with_its_title_wrapped_in_the_week() {
    let mut app = dense_day_app(2, false).await;
    let day = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
    app.snapshot.events[0].start = fixture_local_utc("2026-08-27 10:00");
    app.snapshot.events[0].end = fixture_local_utc("2026-08-27 22:30");
    app.snapshot.events[0].title = "Antje Veranstaltung Stadtführung und Museum".into();
    app.snapshot.events[1].start = fixture_local_utc("2026-08-27 21:00");
    app.snapshot.events[1].end = fixture_local_utc("2026-08-27 23:00");
    app.active_date = day;
    app.zoom = Zoom::Days(7);
    app.timeline_start_minute = 8 * 60;
    app.selected_event = 1;

    // 27 grid rows of 30 minutes: the view ends at 21:30, before the long event does.
    let area = Rect::new(0, 0, 120, 30);
    let Some(CalendarHitGeometry::Week(geometry)) = calendar_hit_geometry(&app, area) else {
        panic!("week geometry must be available");
    };
    let long_id = app.snapshot.events[0].id.clone();
    let long_regions = geometry
        .event_regions
        .iter()
        .filter(|region| region.event_id == long_id)
        .collect::<Vec<_>>();
    let first = long_regions[0];
    assert!(
        first.rect.height >= 10,
        "the first run spans the hours before the overlap"
    );
    assert!(
        long_regions.len() >= 2,
        "the run splits where the short event narrows the long one"
    );
    let bottom = long_regions
        .iter()
        .map(|region| region.rect.y + region.rect.height)
        .max();
    assert_eq!(
        bottom,
        Some(geometry.timed_area.y + geometry.timed_area.height)
    );

    let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let buffer = terminal.backend().buffer();
    let inner = box_inner(Rect::new(
        first.rect.x,
        first.rect.y,
        first.rect.width,
        first.rect.height,
    ));
    let rows = (0..first.rect.height)
        .map(|row| row_text(buffer, Rect::new(inner.x, inner.y + row, inner.width, 1)))
        .collect::<Vec<_>>();
    assert_eq!(rows[0].trim(), "Antje", "{rows:?}");
    assert_eq!(rows[1].trim(), "Veranstaltung", "{rows:?}");
    assert!(rows.iter().any(|row| row.contains("10:00–22:30")));
    let fill = &buffer[(first.rect.x + 2, first.rect.y + first.rect.height - 1)];
    assert!(
        fill.modifier.contains(Modifier::REVERSED),
        "the box is filled to its last row"
    );
    assert_eq!(buffer[(first.rect.x, first.rect.y)].symbol(), "▌");
    assert_eq!(
        buffer[(first.rect.x + first.rect.width - 1, first.rect.y)].symbol(),
        "▐"
    );
    assert!(
        rendered(&terminal).contains('↓'),
        "the event continues below the view"
    );
}

#[tokio::test]
async fn a_selected_box_brightens_its_edges() {
    let mut app = dense_day_app(2, false).await;
    app.zoom = Zoom::Days(1);
    let area = Rect::new(0, 0, 120, 40);
    let Some(CalendarHitGeometry::Day(geometry)) = calendar_hit_geometry(&app, area) else {
        panic!("day geometry must be available");
    };
    let region = geometry
        .event_regions
        .iter()
        .find(|region| region.event_id == app.snapshot.events[0].id)
        .unwrap()
        .rect;
    let edge = |app: &App| {
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, app)).unwrap();
        terminal.backend().buffer()[(region.x, region.y)].clone()
    };
    app.selected_event = 1;
    let plain = edge(&app);
    app.selected_event = 0;
    let selected = edge(&app);
    assert_eq!(plain.symbol(), "▌");
    assert!(plain.modifier.contains(Modifier::REVERSED));
    assert_eq!(
        selected.bg, plain.fg,
        "the selected edge keeps the calendar color"
    );
    assert_ne!(
        plain.fg, selected.fg,
        "the selected edge uses the full text color"
    );
    assert!(selected.modifier.contains(Modifier::BOLD));
}

#[tokio::test]
async fn runs_join_rows_of_one_width_and_split_where_a_short_event_narrows_a_long_one() {
    let mut app = dense_day_app(2, false).await;
    app.snapshot.events[0].start = fixture_local_utc("2026-08-27 08:00");
    app.snapshot.events[0].end = fixture_local_utc("2026-08-27 16:00");
    app.snapshot.events[1].start = fixture_local_utc("2026-08-27 10:00");
    app.snapshot.events[1].end = fixture_local_utc("2026-08-27 11:00");
    let (long, short) = (
        app.snapshot.events[0].clone(),
        app.snapshot.events[1].clone(),
    );
    let events = vec![&long, &short];
    let day = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
    let items = crate::layout::timed_items(ClockZone::Machine, &events, day);
    let cell = Rect::new(10, 2, 30, 16);
    let viewport = crate::layout::TimelineViewport {
        start_minute: 8 * 60,
        minutes_per_row: 30,
        rows: 16,
    };
    let runs = timeline_runs(&timeline_segments(&events, &items, cell, viewport));
    let long_runs = runs
        .iter()
        .filter(|run| run.event_index == 0)
        .collect::<Vec<_>>();
    assert_eq!(
        long_runs.len(),
        3,
        "before, during and after the overlap: {runs:?}"
    );
    assert!(long_runs[0].labeled && !long_runs[1].labeled && !long_runs[2].labeled);
    assert_eq!(long_runs[0].rect, Rect::new(10, 2, 30, 4));
    assert_eq!(long_runs[1].rect.height, 2);
    assert!(long_runs[1].rect.width < 30);
    assert_eq!(long_runs[2].rect, Rect::new(10, 8, 30, 10));
    assert!(long_runs.iter().all(|run| run.is_long));
    let short_run = runs.iter().find(|run| run.event_index == 1).unwrap();
    assert!(short_run.labeled && !short_run.is_long);
    assert_eq!(short_run.rect.y, 6);
    assert_eq!(short_run.rect.height, 2);
    assert_eq!(
        short_run.rect.x,
        long_runs[1].rect.x + long_runs[1].rect.width
    );
    assert!(runs[0].is_long, "the long runs paint first");
}

#[tokio::test]
async fn august_27_timeline_keeps_short_foreground_events_readable_and_hittable() {
    let mut app = august_27_mixed_event_app().await;
    app.zoom = Zoom::Days(1);
    crate::ui::test_support::pin_half_hour_rows(&mut app);
    let area = Rect::new(0, 0, 160, 60);
    let Some(CalendarHitGeometry::Day(geometry)) = calendar_hit_geometry(&app, area) else {
        panic!("day geometry must be available");
    };

    let timed = geometry
        .event_regions
        .iter()
        .filter(|region| region.event_id != "sommerferien")
        .collect::<Vec<_>>();
    assert_eq!(
        timed
            .iter()
            .map(|region| region.event_id.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        7
    );
    assert!(timed.iter().all(|region| {
        region.rect.width > 0
            && region.rect.height > 0
            && region.rect.x >= geometry.timed_area.x
            && region.rect.x.saturating_add(region.rect.width)
                <= geometry
                    .timed_area
                    .x
                    .saturating_add(geometry.timed_area.width)
            && region.rect.y >= geometry.timed_area.y
            && region.rect.y.saturating_add(region.rect.height)
                <= geometry
                    .timed_area
                    .y
                    .saturating_add(geometry.timed_area.height)
    }));

    let region = |title: &str| {
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.title == title)
            .unwrap();
        timed
            .iter()
            .find(|region| region.event_id == event.id)
            .unwrap()
    };
    let nas = region("NAS Backup Disk Check Run 1");
    let standup = region("Dev Stand-up");
    let jira = region("Service Review: Tickets in Jira (Northwind and Globex)");
    let northwind = region("Service Review: Northwind (Servicedesk tickets)");
    assert_ne!(nas.rect, standup.rect);
    assert_ne!(jira.rect, northwind.rect);

    let events = app.visible_events();
    let items = events
        .iter()
        .enumerate()
        .filter(|(_, event)| !event.all_day)
        .filter_map(|(event_index, event)| {
            item_for_day_in(
                &ClockZone::Machine,
                event_index,
                event.start,
                event.end,
                false,
                app.active_date,
            )
        })
        .collect::<Vec<_>>();
    let cell = Rect::new(
        geometry.timed_area.x,
        geometry.timed_area.y,
        geometry.timed_area.width,
        geometry.timed_area.height,
    );
    let segments = timeline_segments(&events, &items, cell, geometry.viewport);
    let maria_index = events
        .iter()
        .position(|event| event.title == "Maria Fieldstone-Vacation")
        .unwrap();
    let lena_index = events
        .iter()
        .position(|event| event.title == "Lena Anne Berglund-Homeoffice")
        .unwrap();
    let nas_index = events
        .iter()
        .position(|event| event.title == "NAS Backup Disk Check Run 1")
        .unwrap();
    let maria_during_three_way = segments
        .iter()
        .find(|segment| {
            segment.event_index == maria_index
                && segment.start_minute == 9 * 60
                && segment.end_minute == 9 * 60 + 30
        })
        .unwrap();
    let maria_after_lena = segments
        .iter()
        .find(|segment| segment.event_index == maria_index && segment.start_minute == 17 * 60)
        .unwrap();
    let nas_segment = segments
        .iter()
        .find(|segment| segment.event_index == nas_index)
        .unwrap();
    assert!(maria_after_lena.rect.width > maria_during_three_way.rect.width);
    assert!(nas_segment.rect.width > cell.width / 2);
    assert!(
        segments
            .iter()
            .filter(|segment| segment.event_index == lena_index)
            .all(|segment| segment.start_minute >= 8 * 60 && segment.end_minute <= 17 * 60)
    );
    // A long segment is a background. Only its painted rail or label answers a click.
    for segment in segments.iter().filter(|segment| !segment.is_long) {
        assert!(matches!(
            &geometry.hit_test(segment.rect.x, segment.rect.y),
            CalendarHitTarget::ExistingEvent { event_id }
                if event_id == &events[segment.event_index].id
        ));
    }

    assert_week_keeps_seven_timed_events(&mut app, area);

    // The segment list is the paint order consumed by hit testing.
    assert!(matches!(
        &geometry.hit_test(nas.rect.x, nas.rect.y),
        CalendarHitTarget::ExistingEvent { event_id } if event_id == &nas.event_id
    ));

    let mut terminal = Terminal::new(TestBackend::new(160, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    let (maria_x, maria_top) = top_left(&segments, maria_index);
    let (lena_x, lena_top) = top_left(&segments, lena_index);
    let buffer = terminal.backend().buffer();
    // The two long events share the background next to the time axis. Each box starts with its
    // left edge. The short events take the rest of the width.
    assert_eq!(maria_x, geometry.timed_area.x);
    assert_eq!(buffer[(maria_x, maria_top)].symbol(), "▌");
    assert_eq!(buffer[(maria_x, maria_top + 1)].symbol(), "▌");
    assert_eq!(buffer[(lena_x, lena_top)].symbol(), "▌");
    assert!(nas_segment.rect.x >= geometry.timed_area.x + 2);
    assert_eq!(
        app.snapshot.events[0].calendar_id, app.snapshot.events[1].calendar_id,
        "the two long events intentionally share a calendar color fixture"
    );
    assert_august_27_day_contents(&contents);
}

/// Gives the top left cell of the segments of one event.
fn top_left(segments: &[crate::layout::TimelineSegment], event_index: usize) -> (u16, u16) {
    segments
        .iter()
        .filter(|segment| segment.event_index == event_index)
        .map(|segment| (segment.rect.y, segment.rect.x))
        .min()
        .map(|(y, x)| (x, y))
        .unwrap()
}

/// Keeps the Week check of the August 27 fixture out of the long Day test body.
fn assert_week_keeps_seven_timed_events(app: &mut App, area: Rect) {
    app.zoom = Zoom::Days(7);
    let Some(CalendarHitGeometry::Week(week_geometry)) = calendar_hit_geometry(app, area) else {
        panic!("week geometry must be available");
    };
    assert_eq!(
        week_geometry
            .event_regions
            .iter()
            .filter(|region| region.event_id != "sommerferien")
            .map(|region| region.event_id.as_str())
            .collect::<std::collections::HashSet<_>>()
            .len(),
        7
    );
    app.zoom = Zoom::Days(1);
}

#[tokio::test]
async fn a_long_event_that_starts_above_the_viewport_gets_a_clipped_rail() {
    let mut app = august_27_mixed_event_app().await;
    app.zoom = Zoom::Days(1);
    // Nine grid rows of one hour each. A start at 12:00 keeps midnight below the grid, so
    // the layout does not move the start up, and the morning events are above the view.
    app.scroll_timeline(12 * 60);
    let mut terminal = Terminal::new(TestBackend::new(160, 14)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    assert!(
        contents.contains('↑'),
        "a clipped Day rail needs a continuous-run start marker: {contents:?}"
    );
}

/// Keeps the text assertions on the rendered August 27 Day buffer out of the long test body.
fn assert_august_27_day_contents(contents: &str) {
    for title in [
        "Maria Fieldstone-Vacation",
        "Lena Anne Berglund-Homeoffice",
        "Children - Music",
        "NAS Backup Disk Check Run 1",
        "Dev Stand-up",
        "Service Review: Tickets in Jira (Northwind and Globex)",
        "Service Review: Northwind (Servicedesk tickets)",
    ] {
        assert!(
            contents.contains(title),
            "{title:?} must remain visible in the final timeline buffer: {contents:?}"
        );
    }
    assert!(
        contents.contains("Maria Fieldstone-Vacation"),
        "long-event title must remain discoverable: {contents:?}"
    );
    assert!(
        contents.contains("▌Lena Anne Berglund-Homeoffice 08:00–17:00"),
        "a long event box starts with its edge, its title and its times: {contents:?}"
    );
    assert_eq!(contents.matches("Maria Fieldstone-Vacation").count(), 1);
    assert_eq!(contents.matches("Lena Anne Berglund-Homeoffice").count(), 1);
    assert!(!contents.contains("│1") && !contents.contains("│2"));
    assert!(
        !contents.contains("Dev Stand-upisk Check Run 1"),
        "a short label must not retain the suffix of an earlier paint: {contents:?}"
    );
    for hour in 24..=35 {
        assert!(
            !contents.contains(&format!("{hour:02}:00")),
            "timeline must stop at the local day boundary: {contents:?}"
        );
    }
}

#[tokio::test]
async fn compact_timeline_keeps_nas_and_dev_on_separate_painted_rows() {
    let mut app = august_27_mixed_event_app().await;
    app.zoom = Zoom::Days(1);
    // At this height the 13-hour window fits in 30-minute rows. The day
    // starts at 08:00, and the rest of the day scrolls.
    let area = Rect::new(0, 0, 160, 35);
    let Some(CalendarHitGeometry::Day(geometry)) = calendar_hit_geometry(&app, area) else {
        panic!("day geometry must be available");
    };
    assert_eq!(geometry.viewport.minutes_per_row, 30);
    assert_eq!(geometry.viewport.start_minute, 8 * 60);

    let find_region = |title: &str| {
        let event = app
            .snapshot
            .events
            .iter()
            .find(|event| event.title == title)
            .unwrap();
        geometry
            .event_regions
            .iter()
            .find(|region| region.event_id == event.id)
            .unwrap()
    };
    let nas = find_region("NAS Backup Disk Check Run 1");
    let standup = find_region("Dev Stand-up");
    assert_eq!(nas.rect.height, 1);
    assert_eq!(standup.rect.height, 1);
    assert_ne!(nas.rect.y, standup.rect.y);

    let mut terminal = Terminal::new(TestBackend::new(160, 35)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    assert!(contents.contains("NAS Backup Disk Check Run 1"));
    assert!(contents.contains("Dev Stand-up"));
    assert!(
        contents.contains("↓"),
        "a long event continuing below a compact viewport needs a cue: {contents:?}"
    );
    assert!(!contents.contains("Dev Stand-upisk Check Run 1"));
}

#[test]
fn week_navigation_rerenders_the_visible_seven_day_window() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.zoom = Zoom::Days(7);
    app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();

    // The day header row of the grid names the visible days. A status can hide the footer.
    let first_day = |app: &App| {
        let start = app.view_range().0.with_timezone(&ClockZone::Machine);
        format!("{} {}", start.format("%a"), start.day())
    };
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let before = first_day(&app);
    assert!(rendered(&terminal).contains(&before));

    app.handle_key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE));
    let after = first_day(&app);
    assert_ne!(before, after);
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let screen = rendered(&terminal);
    assert!(screen.contains(&after), "{screen:?}");
}

#[tokio::test]
async fn timeline_caps_unrenderable_overlap_columns_to_the_terminal_width() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let base = backend
        .events(
            Utc::now() - Duration::days(7),
            Utc::now() + Duration::days(7),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| !event.all_day)
        .unwrap();
    // More concurrent events than a week-cell can render side-by-side
    // must be safely clipped rather than producing an out-of-frame rect.
    let events = (0..200)
        .map(|index| {
            let mut event = base.clone();
            event.id = format!("overlap-{index}");
            event.title = format!("Overlap {index}");
            event
        })
        .collect();
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars,
            events,
            authorization: AuthorizationStatus::FullAccess,
            updated_at: None,
        },
    );
    app.zoom = Zoom::Days(7);
    app.active_date = base.start.with_timezone(&ClockZone::Machine).date_naive();

    let mut terminal = Terminal::new(TestBackend::new(160, 48)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(calendar_hit_geometry(&app, Rect::new(0, 0, 160, 48)).is_some());
}

/// Reads the symbols of the first row of `rect` from the buffer.
fn row_text(buffer: &ratatui::buffer::Buffer, rect: Rect) -> String {
    (rect.x..rect.right())
        .map(|x| buffer[(x, rect.y)].symbol())
        .collect()
}

/// Starts a drag on `event_id` and moves it to `target`, as a pointer drag does.
fn drag_to(app: &mut App, event_id: &str, target: CalendarHitTarget) {
    assert!(app.start_drag_session(
        event_id.into(),
        CalendarHitTarget::ExistingEvent {
            event_id: event_id.into(),
        },
    ));
    assert!(app.update_drag_preview(target));
}

#[tokio::test]
async fn an_all_day_drag_paints_the_ghost_on_the_target_lane() {
    let mut app = dense_day_app(1, true).await;
    app.zoom = Zoom::Days(7);
    let area = Rect::new(0, 0, 120, 40);
    let content = crate::layout::FrameLayout::new(area, app.sidebar_visible).content;
    let events = app.visible_events();
    let layout = TimelineLayout::new(&app, content, &events).unwrap();
    // The rightmost day lies under the corner of the preview box.
    let (day_index, target) = layout
        .days
        .iter()
        .copied()
        .enumerate()
        .rev()
        .find(|(_, day)| *day != app.active_date)
        .unwrap();
    let lane = layout.all_day_lane(day_index, 0);
    drop(events);

    drag_to(
        &mut app,
        "dense-0",
        CalendarHitTarget::AllDayRow { date: target },
    );
    let buffer = crate::ui::test_support::render_buffer(&mut app, 120, 40);
    let contents = buffer
        .content
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect::<String>();
    assert!(row_text(&buffer, lane).starts_with("▷ Dense"), "{contents}");
    let cell = &buffer[(lane.x, lane.y)];
    assert_eq!(Some(cell.fg), accent_style().fg);
    assert!(cell.modifier.contains(accent_style().add_modifier));
    assert!(
        contents.contains(&format!("Target  all-day {target}")),
        "{contents}"
    );
}

#[tokio::test]
async fn an_all_day_drag_back_to_the_start_paints_no_ghost() {
    let mut app = dense_day_app(1, true).await;
    app.zoom = Zoom::Days(7);
    let start = app.active_date;
    drag_to(
        &mut app,
        "dense-0",
        CalendarHitTarget::AllDayRow {
            date: start + Duration::days(1),
        },
    );
    assert!(rendered_text(&mut app).contains('▷'));
    assert!(app.update_drag_preview(CalendarHitTarget::AllDayRow { date: start }));
    assert!(!rendered_text(&mut app).contains('▷'));
}

#[tokio::test]
async fn a_timed_drag_back_to_the_start_paints_no_ghost() {
    use chrono::Timelike as _;
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Days(1);
    crate::ui::test_support::pin_half_hour_rows(&mut app);
    let event = app.snapshot.events[0].clone();
    let local = event.start.with_timezone(&app.clock.zone());
    let minute = u16::try_from(local.hour() * 60 + local.minute()).unwrap();
    let date = local.date_naive();
    drag_to(
        &mut app,
        &event.id,
        CalendarHitTarget::TimedSlot {
            date,
            minute: minute + 60,
        },
    );
    assert!(rendered_text(&mut app).contains('▷'));
    assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot { date, minute }));
    assert!(!rendered_text(&mut app).contains('▷'));
}

/// Renders `app` at 120x60 and gives the symbols of the whole screen.
fn rendered_text(app: &mut App) -> String {
    crate::ui::test_support::render_buffer(app, 120, 60)
        .content
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect()
}

/// Gives the time grids of the Fortnight at 120x40 after the viewport sync of a draw.
fn fortnight_grids(app: &mut App) -> (ratatui::buffer::Buffer, Vec<TimelineLayout>) {
    let buffer = crate::ui::test_support::render_buffer(app, 120, 40);
    let content =
        crate::layout::FrameLayout::new(Rect::new(0, 0, 120, 40), app.sidebar_visible).content;
    let events = app.visible_events();
    let grids = TimelineLayout::grids(app, content, &events).unwrap();
    (buffer, grids)
}

/// Gives the top left point of the first match of `needle` in the buffer.
fn find_in_buffer(buffer: &ratatui::buffer::Buffer, needle: &str) -> Option<(u16, u16)> {
    let length = u16::try_from(needle.chars().count()).unwrap();
    (0..buffer.area.height).find_map(|y| {
        (0..buffer.area.width.saturating_sub(length)).find_map(|x| {
            (row_text(buffer, Rect::new(x, y, length, 1)) == needle).then_some((x, y))
        })
    })
}

#[tokio::test]
async fn the_fortnight_shows_the_now_marker_only_in_the_grid_of_today() {
    let mut app = crate::ui::test_support::fixed_berlin_app(|_| {}).await;
    app.zoom = Zoom::Fortnight;
    let today = app.clock.today();
    // Today lies in the upper grid, then in the lower grid one week later.
    for (active_date, grid_index) in [(today, 0), (today - Duration::days(7), 1)] {
        app.active_date = active_date;
        let (buffer, grids) = fortnight_grids(&mut app);
        let grid = &grids[grid_index];
        let day_index = grid.days.iter().position(|day| *day == today).unwrap();
        let cell = grid.day_cell(day_index);
        let (x, y) = find_in_buffer(&buffer, "━━━━ now").expect("the now marker is drawn");
        assert_eq!(x, cell.x, "{active_date}");
        assert!((cell.y..cell.bottom()).contains(&y), "{active_date}");
        // The marker shows once.
        let rest = Rect::new(0, y + 1, 120, 40 - y - 1);
        assert!(
            (rest.y..rest.bottom())
                .all(|row| !row_text(&buffer, Rect::new(0, row, 120, 1)).contains("━━━━ now"))
        );
    }
}

#[tokio::test]
async fn the_fortnight_draws_two_week_headers_with_their_own_week_numbers() {
    let mut app = crate::ui::test_support::fixed_berlin_app(|_| {}).await;
    app.zoom = Zoom::Fortnight;
    let (buffer, grids) = fortnight_grids(&mut app);
    for grid in &grids {
        let week = grid.days[3].iso_week().week();
        let corner = Rect::new(grid.label_column().x, grid.inner.y, 3, 1);
        assert_eq!(row_text(&buffer, corner), format!("W{week:02}"));
        let header = row_text(&buffer, grid.day_header(0));
        assert!(header.contains(&grid.days[0].day().to_string()), "{header}");
    }
    assert_eq!(grids[1].days[0], grids[0].days[0] + Duration::days(7));
}

#[tokio::test]
async fn a_fortnight_timed_drag_paints_the_ghost_in_the_grid_of_the_target_day() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Fortnight;
    let (_, grids) = fortnight_grids(&mut app);
    let target = grids[1].days[2];
    drag_to(
        &mut app,
        "dense-0",
        CalendarHitTarget::TimedSlot {
            date: target,
            minute: 14 * 60,
        },
    );
    let (buffer, grids) = fortnight_grids(&mut app);
    let Some(DragPreview::Timed {
        proposed_start,
        proposed_end,
        ..
    }) = app.drag_preview()
    else {
        panic!("the drag shows a timed preview");
    };
    assert!(
        grids[0]
            .range_rects(proposed_start, proposed_end)
            .is_empty()
    );
    let rects = grids[1].range_rects(proposed_start, proposed_end);
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].x, grids[1].day_cell(2).x);
    assert!(row_text(&buffer, rects[0]).starts_with('▷'), "{rects:?}");
}

#[tokio::test]
async fn a_muted_rule_separates_the_two_fortnight_grids() {
    let mut app = crate::ui::test_support::fixed_berlin_app(|_| {}).await;
    app.zoom = Zoom::Fortnight;
    let (buffer, grids) = fortnight_grids(&mut app);
    let rule = Rect::new(
        grids[0].inner.x,
        grids[0].inner.bottom(),
        grids[0].inner.width,
        1,
    );
    assert_eq!(rule.y + 1, grids[1].inner.y);
    assert_eq!(row_text(&buffer, rule), "─".repeat(usize::from(rule.width)));
    assert_eq!(buffer[(rule.x, rule.y)].fg, palette().border_muted);
    // No rule below the lower grid.
    let below = Rect::new(rule.x, grids[1].inner.bottom(), rule.width, 1);
    assert!(!row_text(&buffer, below).contains('─'));
}
