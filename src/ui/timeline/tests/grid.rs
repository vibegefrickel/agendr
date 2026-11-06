use super::*;

#[tokio::test]
async fn weekend_columns_get_the_shade_from_the_header_to_the_last_grid_row() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Days(7);
    // A Monday start puts the weekend into the last two columns. The week lies in the past, so
    // that no column gets the today shade.
    app.active_date = NaiveDate::from_ymd_opt(2026, 3, 2).unwrap();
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
