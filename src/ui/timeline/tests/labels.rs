use super::*;
use jiff::civil::date;
use tuilibr::frame::buffer;

#[tokio::test]
async fn one_row_timeline_events_keep_an_identifying_label() {
    let mut app = dense_day_app(2, false).await;
    let day = date(2026, 8, 27);
    app.snapshot.events[0].start = fixture_local_utc("2026-08-16 00:00");
    app.snapshot.events[0].end = fixture_local_utc("2026-08-31 23:59");
    app.snapshot.events[1].start = fixture_local_utc("2026-08-27 09:45");
    app.snapshot.events[1].end = fixture_local_utc("2026-08-27 10:00");
    app.active_date = day;
    app.zoom = Zoom::Days(1);
    // A selected box covers the boxes under it. Without a selection, both boxes show.
    app.selected_event = usize::MAX;

    let mut terminal = Terminal::new(TestBackend::new(120, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(
        buffer::rows(terminal.backend().buffer())
            .concat()
            .contains("▏Dense event 1"),
        "{}",
        buffer::rows(terminal.backend().buffer()).concat()
    );
}

#[tokio::test]
async fn day_timeline_writes_short_event_labels_into_the_final_buffer() {
    let mut app = august_27_mixed_event_app().await;
    app.zoom = Zoom::Days(1);
    assert_eq!(app.visible_events().len(), 8);

    let mut terminal = Terminal::new(TestBackend::new(160, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = buffer::rows(terminal.backend().buffer()).concat();
    for title in ["NAS", "Dev Stand-up", "Service Review"] {
        assert!(
            contents.contains(title),
            "short event label {title:?} was erased from the final buffer: {contents:?}"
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
        let contents = buffer::rows(terminal.backend().buffer()).concat();
        assert!(
            contents.contains('▶'),
            "selected marker missing at width {width}: {contents:?}"
        );
        let selected_cell =
            &terminal.backend().buffer()[(nas_region.rect.x + 1, nas_region.rect.y)];
        assert_eq!(selected_cell.symbol(), "▶");
        assert_eq!(
            selected_cell.fg,
            crate::ui::theme::selected_color(selected_color)
        );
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
