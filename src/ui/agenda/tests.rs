use super::*;
use crate::test_time::{berlin, santiago, utc};
use crate::{
    app::Zoom,
    layout::agenda_event_rows,
    ui::{
        draw, sync_timeline_viewport,
        test_support::{
            agenda_frame_log, august_27_mixed_event_app, dense_day_app, fixture_local_time,
            fixture_local_utc,
        },
    },
};
use jiff::{SignedDuration, ToSpan as _, civil::date};
use ratatui::{Terminal, backend::TestBackend};
use tuilibr::frame::buffer;

#[tokio::test]
async fn agenda_today_reanchors_the_rendered_list_and_retains_only_visible_focus() {
    let today = date(2026, 10, 1);
    let mut app = dense_day_app(30, false).await;
    for (index, event) in app.snapshot.events.iter_mut().enumerate() {
        event.start = fixture_local_utc("2026-10-01 09:00")
            + SignedDuration::from_hours(24 * i64::try_from(index).unwrap());
        event.end = event.start + SignedDuration::from_hours(1);
        event.title = format!("October appointment {index}");
    }
    // A continuation belongs to Today's first section without changing ID.
    app.snapshot.events[0].start -= SignedDuration::from_hours(2 * 24);
    app.zoom = Zoom::Agenda;
    let area = Rect::new(0, 0, 120, 20);
    // The one-day Agenda of the start date shows its own event, or none.
    for (initial, selected) in [
        (today - 30.days(), None),
        (today + 19.days(), Some("dense-19")),
    ] {
        app.active_date = initial;
        app.selected_event = selected.map_or(usize::MAX, |id| {
            app.visible_events()
                .iter()
                .position(|event| event.id == id)
                .unwrap()
        });
        let mut terminal = Terminal::new(TestBackend::new(120, 20)).unwrap();
        terminal
            .draw(|frame| draw_agenda(frame, &app, &app.visible_events(), area))
            .unwrap();
        assert!(!buffer::joined(terminal.backend().buffer()).contains("October appointment 0"));
        app.go_to_today_at(today);
        sync_timeline_viewport(&mut app, area);
        assert_eq!(app.active_date, today);
        assert!(app.selected_event_ref().is_none());
        terminal
            .draw(|frame| draw_agenda(frame, &app, &app.visible_events(), area))
            .unwrap();
        let text = buffer::joined(terminal.backend().buffer());
        assert!(text.contains("October appointment 0"), "{text}");
        assert!(text.contains("↑–10:00"), "{text}");
    }
    app.selected_event = 0;
    app.go_to_today_at(today);
    sync_timeline_viewport(&mut app, area);
    assert_eq!(app.selected_event_ref().unwrap().id, "dense-0");

    // Even a Today occurrence must not scroll away from the first section.
    for event in &mut app.snapshot.events {
        event.start = fixture_local_utc("2026-10-01 09:00");
        event.end = event.start + SignedDuration::from_hours(1);
    }
    app.selected_event = 29;
    app.go_to_today_at(today);
    sync_timeline_viewport(&mut app, area);
    assert!(app.selected_event_ref().is_none());
}

#[tokio::test]
async fn agenda_daily_rows_preserve_spans_and_simultaneous_occurrences_through_cache() {
    let mut app = dense_day_app(1, false).await;
    let template = app.snapshot.events[0].clone();
    let anchor = date(2026, 9, 28);
    let tomorrow = anchor.tomorrow().unwrap();
    let specifications = [
        (
            "span",
            "Colleague Homeoffice",
            "2026-09-28 08:07",
            "2026-09-29 18:07",
        ),
        (
            "teammate",
            "Teammate Homeoffice",
            "2026-09-29 08:00",
            "2026-09-29 17:00",
        ),
        (
            "rec-mon",
            "Recurring homeoffice",
            "2026-09-28 08:00",
            "2026-09-28 17:00",
        ),
        (
            "rec-tue",
            "Recurring homeoffice",
            "2026-09-29 08:00",
            "2026-09-29 17:00",
        ),
        (
            "standup",
            "Dev Stand-up",
            "2026-09-29 09:45",
            "2026-09-29 10:00",
        ),
        (
            "weekly",
            "Weekly Update",
            "2026-09-29 10:30",
            "2026-09-29 11:00",
        ),
        (
            "biweekly",
            "2 weekly Meeting",
            "2026-09-29 11:45",
            "2026-09-29 12:15",
        ),
        (
            "lesson",
            "Children Lesson",
            "2026-09-29 16:15",
            "2026-09-29 18:30",
        ),
        (
            "dance",
            "Children Dance",
            "2026-09-29 18:00",
            "2026-09-29 19:00",
        ),
    ];
    app.snapshot.events = specifications
        .iter()
        .map(|(id, title, start, end)| {
            let mut event = template.clone();
            event.id = (*id).into();
            event.title = (*title).into();
            event.start = fixture_local_utc(start);
            event.end = fixture_local_utc(end);
            event.has_recurrence = id.starts_with("rec-") || *id == "teammate";
            event
        })
        .collect();
    // Two days of rows come from the two-day window. The one-day Agenda draws one of them.
    app.zoom = Zoom::Days(2);
    app.active_date = anchor;
    let directory = tempfile::tempdir().unwrap();
    let cache = crate::cache::Cache::open(directory.path().join("agenda.sqlite3")).unwrap();
    cache.save_calendars(&app.snapshot.calendars).unwrap();
    let (start, end) = app.view_range();
    cache
        .replace_events(start, end, &app.snapshot.events)
        .unwrap();
    assert_eq!(
        cache.load_snapshot().unwrap().events.len(),
        specifications.len()
    );
    for selected_id in ["span", "teammate", "rec-tue"] {
        app.selected_event = app
            .visible_events()
            .iter()
            .position(|event| event.id == selected_id)
            .unwrap();
        let mut snapshot = cache.load_snapshot().unwrap();
        snapshot.events.reverse();
        app.apply_update(crate::app::WorkerUpdate::Snapshot(snapshot));
        assert_eq!(app.selected_event_ref().unwrap().id, selected_id);
    }
    let visible = app.visible_events();
    let rows = agenda_event_rows(
        &app.clock.zone(),
        &visible,
        anchor,
        tomorrow.tomorrow().unwrap(),
    );
    let tuesday_ids = rows
        .iter()
        .filter(|(date, _)| *date == tomorrow)
        .map(|(_, index)| visible[*index].id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(tuesday_ids.len(), 8);
    for id in [
        "span", "teammate", "rec-tue", "standup", "weekly", "biweekly", "lesson", "dance",
    ] {
        assert!(tuesday_ids.contains(&id), "missing {id}");
    }
    assert!(
        rows.iter()
            .any(|(date, index)| *date == anchor && visible[*index].id == "rec-mon")
    );
    app.zoom = Zoom::Agenda;
    app.active_date = tomorrow;
    app.selected_event = usize::MAX;
    let mut terminal = Terminal::new(TestBackend::new(140, 35)).unwrap();
    terminal
        .draw(|frame| draw_agenda(frame, &app, &app.visible_events(), frame.area()))
        .unwrap();
    let output = buffer::joined(terminal.backend().buffer());
    assert_eq!(output.matches("Colleague Homeoffice").count(), 1);
    assert!(output.contains("Teammate Homeoffice"));
    assert!(output.contains("↑–18:07"));
}

#[tokio::test]
async fn agenda_keeps_every_visible_event_and_places_spans_on_its_first_day() {
    let mut app = august_27_mixed_event_app().await;
    app.zoom = Zoom::Agenda;

    let visible = app.visible_events();
    assert_eq!(visible.len(), 8);
    let titles = visible
        .iter()
        .map(|event| event.title.clone())
        .collect::<Vec<_>>();

    let mut terminal = Terminal::new(TestBackend::new(120, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = buffer::joined(terminal.backend().buffer());
    for title in &titles {
        assert!(
            contents.contains(title),
            "missing {title:?} in {contents:?}"
        );
    }
    assert!(contents.contains("Thursday, August 27"), "{contents:?}");
    assert!(!contents.contains("Monday, August 17"), "{contents:?}");

    app.selected_event = titles.len() - 1;
    let selected_title = titles.last().unwrap();
    let mut short_terminal = Terminal::new(TestBackend::new(120, 8)).unwrap();
    short_terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(
        buffer::joined(short_terminal.backend().buffer()).contains(selected_title),
        "the existing stateful agenda list must scroll to the selected event"
    );
}

#[tokio::test]
async fn an_agenda_frame_logs_nothing_at_debug_and_its_rows_at_trace() {
    let log = agenda_frame_log("debug").await;
    assert_eq!(log, "");
    let log = agenda_frame_log("trace").await;
    for line in ["agenda render", "agenda state", "agenda event row"] {
        assert!(log.contains(line), "{line}: {log}");
    }
}

#[test]
fn the_list_area_is_centered_and_at_most_80_columns_wide() {
    let inner = Rect::new(1, 1, 118, 36);
    assert_eq!(agenda_list_area(inner, 5), Rect::new(20, 16, 80, 5));
    let inner = Rect::new(1, 1, 198, 46);
    assert_eq!(agenda_list_area(inner, 6), Rect::new(60, 21, 80, 6));
    let narrow = Rect::new(1, 1, 50, 20);
    assert_eq!(agenda_list_area(narrow, 4), Rect::new(1, 9, 50, 4));
}

#[test]
fn the_list_area_takes_the_full_height_when_the_rows_do_not_fit() {
    let inner = Rect::new(1, 1, 118, 10);
    assert_eq!(agenda_list_area(inner, 40), Rect::new(20, 1, 80, 10));
}

#[tokio::test]
async fn the_time_range_shows_arrows_for_a_multi_day_event() {
    let app = dense_day_app(1, false).await;
    let zone = app.clock.zone();
    let date = app.active_date;
    let mut event = app.snapshot.events[0].clone();
    event.start = fixture_local_time(date, "09:00");
    event.end = fixture_local_time(date, "10:30");
    assert_eq!(time_range_text(&app, &event, date, &zone), "09:00–10:30");
    event.start = fixture_local_time(date - 1.day(), "22:00");
    assert_eq!(time_range_text(&app, &event, date, &zone), "↑–10:30");
    event.start = fixture_local_time(date, "09:00");
    event.end = fixture_local_time(date + 1.day(), "08:00");
    assert_eq!(time_range_text(&app, &event, date, &zone), "09:00–↓");
    event.end = fixture_local_time(date + 1.day(), "00:00");
    assert_eq!(time_range_text(&app, &event, date, &zone), "09:00–00:00");
}

#[tokio::test]
async fn the_agenda_shows_the_header_all_day_first_ranges_and_the_selection() {
    let mut app = dense_day_app(2, false).await;
    app.zoom = Zoom::Agenda;
    let date = app.active_date;
    app.snapshot.events[0].start = fixture_local_time(date, "09:00");
    app.snapshot.events[0].end = fixture_local_time(date, "10:00");
    app.snapshot.events[0].title = "Timed meeting".to_owned();
    app.snapshot.events[0].location = "Room 4".to_owned();
    let all_day = &mut app.snapshot.events[1];
    all_day.all_day = true;
    all_day.all_day_start_date = Some(date);
    all_day.all_day_end_date_exclusive = date.tomorrow().ok();
    all_day.start = fixture_local_time(date, "00:00");
    all_day.end = fixture_local_time(date.tomorrow().unwrap(), "00:00");
    all_day.title = "Holiday".to_owned();
    // The all-day event is the first visible event, so the timed event is the second.
    app.selected_event = 1;
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| draw_agenda(frame, &app, &app.visible_events(), frame.area()))
        .unwrap();
    let output = buffer::joined(terminal.backend().buffer());
    let holiday = output.find("Holiday").unwrap();
    let timed = output.find("09:00–10:00").unwrap();
    assert!(holiday < timed, "{output}");
    assert!(output.contains("Timed meeting  Room 4"), "{output}");
    let buffer = terminal.backend().buffer();
    let markers = buffer
        .content
        .iter()
        .enumerate()
        .filter(|(_, cell)| cell.symbol() == "▶")
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    assert_eq!(markers.len(), 1, "{output}");
    let width = usize::from(buffer.area.width);
    let (marker_row, list_left) = (markers[0] / width, markers[0] % width);
    let marker_y = u16::try_from(marker_row).unwrap();
    assert!(
        buffer::row(buffer, marker_y).contains("Timed meeting"),
        "{output}"
    );
    // The selection style covers the whole row of the list, and no other row.
    let row_is_reversed = |row: usize, column: usize| {
        buffer.content[row * width + column].bg == tuilibr::frame::accent()
    };
    assert!((list_left..list_left + 80).all(|column| row_is_reversed(marker_row, column)));
    assert!(!row_is_reversed(marker_row - 1, list_left + 5));
    assert!(output.contains(&date.strftime("%A, %B %-d").to_string()));
}

#[tokio::test]
async fn the_header_rule_matches_the_date_and_the_details_start_in_one_column() {
    let mut app = dense_day_app(3, false).await;
    app.zoom = Zoom::Agenda;
    let date = app.active_date;
    let mut event =
        |index: usize, start: &str, end: &str, title: &str, location: &str, notes: &str| {
            let event = &mut app.snapshot.events[index];
            event.start = fixture_local_time(date, start);
            event.end = fixture_local_time(date, end);
            event.title = title.to_owned();
            event.location = location.to_owned();
            event.notes = notes.to_owned();
        };
    event(0, "09:00", "10:00", "Short", "Room 4", "");
    event(
        1,
        "11:00",
        "12:00",
        "A much longer title",
        "",
        "Bring the slides\nand a cable",
    );
    event(2, "13:00", "14:00", "Mid title", "", "");
    app.selected_event = usize::MAX;
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| draw_agenda(frame, &app, &app.visible_events(), frame.area()))
        .unwrap();
    let output = buffer::joined(terminal.backend().buffer());
    let lines = buffer::rows(terminal.backend().buffer());
    let label = date.strftime("%A, %B %-d").to_string();
    let header = lines.iter().position(|line| line.contains(&label)).unwrap();
    // The drawn label can start with the TODAY block, so the test reads it from the row. The
    // trim removes the leading space of the block, so the test adds it back.
    let label = lines[header].trim().to_owned();
    let label = if label.starts_with("TODAY") {
        format!(" {label}")
    } else {
        label
    };
    let label_start = lines[header].find(&label).unwrap();
    let rule = &lines[header + 1];
    let rule_start = rule.find('─').unwrap();
    let rule_width = rule.chars().filter(|glyph| *glyph == '─').count();
    assert_eq!(rule_width, label.chars().count(), "{output}");
    assert_eq!(
        rule_start, label_start,
        "the rule sits under the date: {output}"
    );
    assert!(
        lines[header + 2].trim().is_empty(),
        "a blank row follows the rule: {output}"
    );
    // The details start in one column, after the widest title.
    let room = lines.iter().find(|line| line.contains("Room 4")).unwrap();
    let slides = lines
        .iter()
        .find(|line| line.contains("Bring the slides"))
        .unwrap();
    assert_eq!(
        room.find("Room 4"),
        slides.find("Bring the slides"),
        "{output}"
    );
    assert_eq!(
        room.find("Room 4").unwrap(),
        room.find("Short").unwrap() + "A much longer title".len() + 2,
        "{output}"
    );
    assert!(
        !output.contains("and a cable"),
        "only the first line of the notes: {output}"
    );
}

#[tokio::test]
async fn a_day_without_events_shows_no_events_and_its_date() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Agenda;
    app.active_date = date(2030, 1, 2);
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| draw_agenda(frame, &app, &app.visible_events(), frame.area()))
        .unwrap();
    let output = buffer::joined(terminal.backend().buffer());
    assert!(output.contains("No events"), "{output}");
    assert!(output.contains("Wednesday, January 2"), "{output}");
}

#[tokio::test]
async fn the_12_hour_range_column_is_17_columns_wide() {
    let mut app = dense_day_app(1, false).await;
    app.config.time_format = "12h".to_owned();
    app.zoom = Zoom::Agenda;
    let date = app.active_date;
    app.snapshot.events[0].start = fixture_local_time(date, "12:00");
    app.snapshot.events[0].end = fixture_local_time(date, "23:30");
    app.snapshot.events[0].title = "Long day".to_owned();
    app.selected_event = usize::MAX;
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| draw_agenda(frame, &app, &app.visible_events(), frame.area()))
        .unwrap();
    let output = buffer::joined(terminal.backend().buffer());
    assert!(output.contains("12:00 PM–11:30 PM  ● Long day"), "{output}");
}

#[tokio::test]
async fn the_header_of_today_starts_with_the_today_block() {
    let mut app = crate::ui::test_support::fixed_berlin_app(|_| {}).await;
    let buffer = crate::ui::test_support::render_buffer(&mut app, 120, 40);
    let lines = buffer::rows(&buffer);
    let y = lines
        .iter()
        .position(|line| line.contains(" TODAY  Wednesday, January 14 "))
        .expect("the header names today with the block");
    let x = lines[y].find("TODAY").unwrap();
    let block = &buffer[(u16::try_from(x).unwrap(), u16::try_from(y).unwrap())];
    assert_eq!(block.fg, today_style().fg.unwrap());
    assert!(block.modifier.contains(ratatui::style::Modifier::REVERSED));
    assert!(!lines.iter().any(|line| line.contains("Today,")));
    // The rule under the header is as wide as the block and the date.
    let rule = lines[y + 1].chars().filter(|glyph| *glyph == '─').count();
    assert_eq!(rule, " TODAY  Wednesday, January 14".chars().count());
}

#[tokio::test]
async fn the_detail_joins_the_lines_of_an_address_with_a_comma() {
    let mut event = dense_day_app(1, false).await.snapshot.events[0].clone();
    event.location = "Augustusplatz 1\nLeipzig".into();
    event.notes = "Bring the card".into();
    assert_eq!(
        event_detail(&event).as_deref(),
        Some("Augustusplatz 1, Leipzig")
    );
    event.location = "Room 4".into();
    assert_eq!(event_detail(&event).as_deref(), Some("Room 4"));
    event.location = " \n ".into();
    assert_eq!(event_detail(&event).as_deref(), Some("Bring the card"));
}

#[test]
fn a_one_row_area_shows_no_empty_state() {
    let date = date(2026, 1, 14);
    let mut terminal = Terminal::new(TestBackend::new(30, 1)).unwrap();
    terminal
        .draw(|frame| draw_no_events(frame, Rect::new(0, 0, 30, 1), date, date))
        .unwrap();
    assert_eq!(buffer::joined(terminal.backend().buffer()).trim(), "");
    let mut terminal = Terminal::new(TestBackend::new(30, 2)).unwrap();
    terminal
        .draw(|frame| draw_no_events(frame, Rect::new(0, 0, 30, 2), date, date))
        .unwrap();
    assert!(buffer::joined(terminal.backend().buffer()).contains("No events"));
}

#[test]
fn the_day_label_names_tomorrow_and_a_later_day_by_its_date() {
    let today = date(2026, 1, 14);
    let text = |date: Date| {
        day_label(date, today, Style::default())
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>()
    };
    assert_eq!(text(today + 1.day()), "Tomorrow, Thursday, January 15");
    assert_eq!(text(today + 2.days()), "Friday, January 16");
    assert_eq!(text(today - 1.day()), "Tuesday, January 13");
}

#[tokio::test]
async fn an_event_that_ends_at_a_gap_day_start_does_not_end_after_its_day() {
    let app = dense_day_app(1, false).await;
    let mut party = app.snapshot.events[0].clone();
    // Chile skips 2026-09-06 00:00: 20:00 (UTC-4) to the day start at 01:00 (UTC-3).
    party.start = utc(2026, 9, 6, 0, 0, 0);
    party.end = utc(2026, 9, 6, 4, 0, 0);
    assert!(!ends_after(&party, date(2026, 9, 5), &santiago()));
    assert!(ends_after(&party, date(2026, 9, 4), &santiago()));
}

#[tokio::test]
async fn the_agenda_before_a_long_gap_keeps_its_timed_events() {
    let app = dense_day_app(1, false).await;
    let mut party = app.snapshot.events[0].clone();
    // Samoa skipped all of 2011-12-30. 20:00 to 24:00 on 2011-12-29 is UTC-10.
    party.start = utc(2011, 12, 30, 6, 0, 0);
    party.end = utc(2011, 12, 30, 10, 0, 0);
    let zone = TimeZone::get("Pacific/Apia").unwrap();
    let before = date(2011, 12, 29);
    assert_eq!(
        agenda_event_rows(&zone, &[&party], before, date(2011, 12, 31)),
        vec![(before, 0)]
    );
}

#[tokio::test]
async fn a_zero_length_event_at_the_day_start_has_a_row_on_that_day() {
    let app = dense_day_app(1, false).await;
    let mut reminder = app.snapshot.events[0].clone();
    // 2026-11-28 00:00 in Berlin is 2026-11-27 23:00 UTC.
    reminder.start = utc(2026, 11, 27, 23, 0, 0);
    reminder.end = reminder.start;
    let day = date(2026, 11, 28);
    assert_eq!(
        agenda_event_rows(&berlin(), &[&reminder], day - 1.day(), day + 1.day()),
        vec![(day, 0)]
    );
}

#[tokio::test]
async fn today_keeps_the_header_and_clears_a_selection_below_the_viewport() {
    let mut app = dense_day_app(17, false).await;
    app.zoom = Zoom::Agenda;
    let today = app.clock.today();
    // At 120x20, the list has 18 lines. The header takes lines 0 to 2, so row `r` is line
    // `r + 2`. Rows 16 and 17 are below the viewport. Row 15 is the last visible row.
    for (index, kept) in [(14, true), (15, false), (16, false)] {
        app.active_date = today;
        app.selected_event = index;
        app.go_to_today_at(today);
        let buffer = crate::ui::test_support::render_buffer(&mut app, 120, 20);
        let text = buffer::joined(&buffer);
        assert!(text.contains(" TODAY "), "row {}: {text}", index + 1);
        assert_eq!(
            app.selected_event_ref().is_some(),
            kept,
            "row {}",
            index + 1
        );
    }
}
