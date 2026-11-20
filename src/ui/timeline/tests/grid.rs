use super::*;
use crate::model::local_time;
use crate::test_time::berlin;
use jiff::SignedDuration;
use jiff::civil::date;
use jiff::{Timestamp, tz::TimeZone};
use tuilibr::frame::buffer;

#[tokio::test]
async fn weekend_columns_get_the_shade_from_the_header_to_the_last_grid_row() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Days(7);
    // A Monday start puts the weekend into the last two columns. The week lies in the past, so
    // that no column gets the today shade.
    app.active_date = date(2026, 3, 2);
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
    assert!(
        buffer::rows(terminal.backend().buffer())
            .concat()
            .contains("more")
    );
}

#[tokio::test]
async fn the_timeline_corner_shows_the_iso_week_of_the_first_day() {
    let mut app = august_27_mixed_event_app().await;
    // August 27, 2026 is a Thursday in ISO week 35.
    app.zoom = Zoom::Days(1);
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = buffer::rows(terminal.backend().buffer()).concat();
    assert!(contents.contains("W35"), "{contents}");

    app.zoom = Zoom::Days(7);
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = buffer::rows(terminal.backend().buffer()).concat();
    assert!(contents.contains("W35"), "{contents}");
}

#[tokio::test]
async fn a_rolling_week_shows_the_iso_week_of_its_fourth_day() {
    let mut app = august_27_mixed_event_app().await;
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    // Both windows hold mostly days of ISO week 45. That week starts on Monday, November 2, 2026.
    for (week_start, first_day) in [("monday", (2026, 10, 31)), ("sunday", (2026, 11, 1))] {
        app.config.week_start = week_start.into();
        app.zoom = Zoom::Days(7);
        app.active_date = date(first_day.0, first_day.1, first_day.2);
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(
            buffer::rows(terminal.backend().buffer())
                .concat()
                .contains("W45"),
            "{week_start}"
        );
    }
    app.zoom = Zoom::Days(1);
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(
        buffer::rows(terminal.backend().buffer())
            .concat()
            .contains("W44")
    );
}

#[test]
fn week_navigation_rerenders_the_visible_seven_day_window() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.zoom = Zoom::Days(7);
    app.active_date = date(2026, 9, 10);
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();

    // The day header row of the grid names the visible days.
    let first_day = |app: &App| {
        let start = app.view_range().0.to_zoned_datetime(TimeZone::system());
        format!("{} {}", start.strftime("%a"), start.day())
    };
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let before = first_day(&app);
    assert!(
        buffer::rows(terminal.backend().buffer())
            .concat()
            .contains(&before)
    );

    app.handle_key(KeyEvent::new(KeyCode::Char('l'), KeyModifiers::NONE));
    let after = first_day(&app);
    assert_ne!(before, after);
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let screen = buffer::rows(terminal.backend().buffer()).concat();
    assert!(screen.contains(&after), "{screen:?}");
}

#[tokio::test]
async fn timeline_caps_unrenderable_overlap_columns_to_the_terminal_width() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let base = backend
        .events(
            Timestamp::now() - SignedDuration::from_hours(7 * 24),
            Timestamp::now() + SignedDuration::from_hours(7 * 24),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| !event.all_day)
        .unwrap();
    // If more events overlap than a week cell can show side by side, the layout clips them. No
    // rect leaves the frame.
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
    app.active_date = base.start.to_zoned_datetime(TimeZone::system()).date();

    let mut terminal = Terminal::new(TestBackend::new(160, 48)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    assert!(calendar_hit_geometry(&app, Rect::new(0, 0, 160, 48)).is_some());
}

#[tokio::test]
async fn a_time_grid_without_room_for_its_columns_says_so() {
    let mut app = crate::ui::test_support::fixed_berlin_app(|_| {}).await;
    app.zoom = Zoom::Days(11);
    let mut terminal = Terminal::new(TestBackend::new(60, 30)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = buffer::rows(terminal.backend().buffer()).concat();
    assert!(
        contents.contains("The time grid needs more space"),
        "{contents}"
    );
}

#[tokio::test]
async fn j_walks_the_all_day_lanes_and_the_timed_events_in_the_drawn_order() {
    use crate::ui::test_support::{FIXTURE_DAY, fixed_berlin_app, press, render_buffer};
    let midnight = |date: Date| {
        local_time::resolve(&berlin(), date.at(0, 0, 0, 0))
            .single()
            .unwrap()
            .timestamp()
    };
    let mut app = fixed_berlin_app(|events| {
        events
            .retain(|event| event.title == "Team stand-up" || event.title == "Architecture review");
        // Three birthdays with one start: their IDs sort in another order than the list.
        for id in ["c", "a", "b"] {
            let mut birthday = events[0].clone();
            birthday.id = id.into();
            birthday.title = format!("Birthday {}", id.to_uppercase());
            birthday.all_day = true;
            birthday.all_day_start_date = Some(FIXTURE_DAY);
            birthday.all_day_end_date_exclusive = FIXTURE_DAY.tomorrow().ok();
            birthday.start = midnight(FIXTURE_DAY);
            birthday.end = midnight(FIXTURE_DAY.tomorrow().unwrap());
            events.push(birthday);
        }
    })
    .await;
    app.zoom = Zoom::Days(1);
    app.selected_event = usize::MAX;
    let buffer = render_buffer(&mut app, 120, 40);
    let titles = [
        "Birthday A",
        "Birthday B",
        "Birthday C",
        "Team stand-up",
        "Architecture review",
    ];
    let mut drawn = titles
        .iter()
        .map(|title| {
            let (_, y) = buffer::find(&buffer, title).unwrap_or_else(|| panic!("{title} is drawn"));
            (y, *title)
        })
        .collect::<Vec<_>>();
    drawn.sort_unstable();
    let selected = (0..titles.len())
        .map(|_| {
            press(&mut app, KeyCode::Char('j'));
            app.selected_event_ref().unwrap().title.clone()
        })
        .collect::<Vec<_>>();
    assert_eq!(
        selected,
        drawn
            .iter()
            .map(|(_, title)| (*title).to_owned())
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn grid_marks_sit_at_the_top_edge_of_their_row() {
    let mut app = dense_day_app(0, false).await;
    app.zoom = Zoom::Days(7);
    // The week lies in the past, so that no NOW line covers a mark.
    app.active_date = date(2026, 3, 2);
    let area = Rect::new(0, 0, 120, 40);
    let Some(CalendarHitGeometry::Week(geometry)) = calendar_hit_geometry(&app, area) else {
        panic!("week geometry must be available");
    };
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let buffer = terminal.backend().buffer();
    let x = geometry.day_columns[0].rect.x;
    let viewport = geometry.viewport;
    assert!(
        viewport.minutes_per_row < 60,
        "the grid needs rows inside an hour"
    );
    for row in 0..viewport.rows {
        let minute = viewport.start_minute + row * viewport.minutes_per_row;
        let expected = if minute % 60 == 0 {
            HOUR_MARK
        } else {
            ROW_MARK
        };
        let y = geometry.timed_area.y + row;
        assert_eq!(
            buffer[(x, y)].symbol(),
            expected,
            "row {row}, minute {minute}"
        );
    }
}
