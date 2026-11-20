use super::*;
use jiff::{civil::date, tz::TimeZone};
use tuilibr::frame::buffer;

#[tokio::test]
async fn timeline_paints_short_events_after_a_multiday_timed_background() {
    let mut app = dense_day_app(7, false).await;
    let day = date(2026, 8, 27);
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

async fn two_long_events_app() -> App {
    let mut app = dense_day_app(2, false).await;
    for (index, event) in app.snapshot.events.iter_mut().enumerate() {
        event.title = format!("Marathon {index}");
        event.start = fixture_local_utc("2026-08-27 08:00");
        event.end = fixture_local_utc("2026-08-27 16:00");
    }
    app.active_date = date(2026, 8, 27);
    app.zoom = Zoom::Days(1);
    // Without a selection, the two boxes share the width.
    app.selected_event = usize::MAX;
    app
}

#[tokio::test]
async fn long_events_with_the_same_start_keep_their_own_labels() {
    let app = two_long_events_app().await;
    let mut terminal = Terminal::new(TestBackend::new(120, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = buffer::rows(terminal.backend().buffer()).concat();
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
async fn selected_timeline_events_take_the_partner_color_and_use_the_hit_test_identity() {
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
    // The selected box takes the full width of the day, so the hit test gives its new place.
    let Some(CalendarHitGeometry::Day(geometry)) = calendar_hit_geometry(&app, area) else {
        panic!("day geometry must be available");
    };
    let nas_region = geometry
        .event_regions
        .iter()
        .rev()
        .find(|region| region.event_id == nas.0)
        .unwrap();
    assert_eq!(nas_region.rect.width, geometry.day_columns[0].rect.width);

    let mut terminal = Terminal::new(TestBackend::new(160, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = buffer::rows(terminal.backend().buffer()).concat();
    assert!(
        contents.contains("▶ NAS Backup Disk Check Run 1"),
        "{contents:?}"
    );
    assert!(contents.contains("▏Dev Stand-up"), "{contents:?}");
    let cell = &terminal.backend().buffer()[(nas_region.rect.x + 1, nas_region.rect.y)];
    assert_eq!(cell.symbol(), "▶");
    assert_eq!(
        cell.fg,
        crate::ui::theme::selected_color(nas_color),
        "the selection takes the partner of the calendar color"
    );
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
            buffer::rows(terminal.backend().buffer())
                .concat()
                .contains(marker),
            "selected {title:?} needs an explicit marker"
        );
    }
}

#[tokio::test]
async fn a_long_event_paints_a_full_box_with_its_title_wrapped_in_the_week() {
    let mut app = dense_day_app(2, false).await;
    let day = date(2026, 8, 27);
    app.snapshot.events[0].start = fixture_local_utc("2026-08-27 10:00");
    app.snapshot.events[0].end = fixture_local_utc("2026-08-27 22:30");
    app.snapshot.events[0].title = "Antje Veranstaltung Stadtführung und Museum".into();
    app.snapshot.events[1].start = fixture_local_utc("2026-08-27 21:00");
    app.snapshot.events[1].end = fixture_local_utc("2026-08-27 23:00");
    app.active_date = day;
    app.zoom = Zoom::Days(7);
    app.timeline_start_minute = 8 * 60;
    // Without a selection, every box shows its times and keeps its own width.
    app.selected_event = usize::MAX;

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
    assert_eq!(buffer[(first.rect.x, first.rect.y)].symbol(), "▏");
    assert_eq!(
        buffer[(first.rect.x + first.rect.width - 1, first.rect.y)].symbol(),
        "▕"
    );
    assert!(
        buffer::rows(terminal.backend().buffer())
            .concat()
            .contains('↓'),
        "the event continues below the view"
    );
}

#[tokio::test]
async fn a_selected_box_gets_wide_edges_and_a_lighter_shade() {
    let mut app = dense_day_app(2, false).await;
    app.zoom = Zoom::Days(1);
    app.selected_event = usize::MAX;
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
    let plain = edge(&app);
    app.selected_event = 0;
    let selected = edge(&app);
    assert_eq!(plain.symbol(), "▏");
    assert_eq!(selected.symbol(), "▌");
    // Both edges show the terminal background on the color of their box.
    assert!(plain.modifier.contains(Modifier::REVERSED));
    assert!(
        selected
            .modifier
            .contains(Modifier::REVERSED | Modifier::BOLD)
    );
    assert_eq!(selected.fg, crate::ui::theme::selected_color(plain.fg));
    assert_ne!(selected.fg, plain.fg);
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
    let day = date(2026, 8, 27);
    let items = crate::layout::timed_items(&TimeZone::system(), &events, day);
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
async fn a_long_event_that_starts_above_the_viewport_gets_a_clipped_rail() {
    let mut app = august_27_mixed_event_app().await;
    app.zoom = Zoom::Days(1);
    // Nine grid rows of one hour each. A start at 12:00 keeps midnight below the grid, so
    // the layout does not move the start up, and the morning events are above the view.
    app.scroll_timeline(12 * 60);
    let mut terminal = Terminal::new(TestBackend::new(160, 14)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = buffer::rows(terminal.backend().buffer()).concat();
    assert!(
        contents.contains('↑'),
        "a clipped Day rail needs a continuous-run start marker: {contents:?}"
    );
}

#[tokio::test]
async fn the_selected_box_covers_the_full_column_and_the_others_show_only_their_title() {
    let mut app = two_long_events_app().await;
    let mut third = app.snapshot.events[0].clone();
    third.id = "evening".into();
    third.title = "Evening".into();
    third.start = fixture_local_utc("2026-08-27 18:00");
    third.end = fixture_local_utc("2026-08-27 19:00");
    app.snapshot.events.push(third);
    app.selected_event = 0;
    let area = Rect::new(0, 0, 120, 60);
    let Some(CalendarHitGeometry::Day(geometry)) = calendar_hit_geometry(&app, area) else {
        panic!("day geometry must be available");
    };
    let column = geometry.day_columns[0].rect;
    let selected_id = app.visible_events()[0].id.clone();
    let selected = geometry
        .event_regions
        .last()
        .expect("the selected box comes last");
    assert_eq!(selected.event_id, selected_id);
    assert_eq!(
        (selected.rect.x, selected.rect.width),
        (column.x, column.width)
    );
    // A click on the right half reaches the selected event, not the one under it.
    let x = column.x + column.width - 1;
    assert!(matches!(
        geometry.hit_test(x, selected.rect.y + 1),
        CalendarHitTarget::ExistingEvent { event_id } if event_id == selected_id
    ));
    let mut terminal = Terminal::new(TestBackend::new(120, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = buffer::rows(terminal.backend().buffer()).concat();
    let selected_title = app.visible_events()[0].title.clone();
    let covered_title = app.visible_events()[1].title.clone();
    assert!(
        contents.contains(&format!("▶ {selected_title} 08:00–16:00")),
        "{contents}"
    );
    assert!(!contents.contains(&covered_title), "{contents}");
    // The evening box shows its title, but not its times.
    assert!(contents.contains("Evening"), "{contents}");
    assert!(!contents.contains("18:00–19:00"), "{contents}");
}
