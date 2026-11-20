use super::*;
use jiff::tz::TimeZone;
use tuilibr::frame::buffer;

#[tokio::test]
async fn august_27_timeline_keeps_short_foreground_events_readable_and_hittable() {
    let mut app = august_27_mixed_event_app().await;
    app.zoom = Zoom::Days(1);
    // Without a selection, every box keeps its place and shows its times.
    app.selected_event = usize::MAX;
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
                &TimeZone::system(),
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

    // The hit testing reads the segment list in its paint order.
    assert!(matches!(
        &geometry.hit_test(nas.rect.x, nas.rect.y),
        CalendarHitTarget::ExistingEvent { event_id } if event_id == &nas.event_id
    ));

    let mut terminal = Terminal::new(TestBackend::new(160, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = buffer::rows(terminal.backend().buffer()).concat();
    let (maria_x, maria_top) = top_left(&segments, maria_index);
    let (lena_x, lena_top) = top_left(&segments, lena_index);
    let buffer = terminal.backend().buffer();
    // The two long events share the background next to the time axis. Each box starts with its
    // left edge. The short events take the rest of the width.
    assert_eq!(maria_x, geometry.timed_area.x);
    assert_eq!(buffer[(maria_x, maria_top)].symbol(), "▏");
    assert_eq!(buffer[(maria_x, maria_top + 1)].symbol(), "▏");
    assert_eq!(buffer[(lena_x, lena_top)].symbol(), "▏");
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

/// Keeps the Week assertions of the August 27 fixture out of the long Day test body.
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
        contents.contains("▏Lena Anne Berglund-Homeoffice 08:00–17:00"),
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
    let contents = buffer::rows(terminal.backend().buffer()).concat();
    assert!(contents.contains("NAS Backup Disk Check Run 1"));
    assert!(contents.contains("Dev Stand-up"));
    assert!(
        contents.contains("↓"),
        "a long event continuing below a compact viewport needs a cue: {contents:?}"
    );
    assert!(!contents.contains("Dev Stand-upisk Check Run 1"));
}
