use crate::{
    app::{App, Clock, Zoom},
    backend::CalendarBackend,
    config::Config,
    hit_test::CalendarHitTarget,
    model::{AuthorizationStatus, Snapshot},
    test_time::{berlin, zoned},
    ui::draw,
};
use jiff::SignedDuration;
use ratatui::{Terminal, backend::TestBackend};
use tuilibr::frame::buffer;

/// The fixed clock of these tests: Wednesday 21 October 2026, noon in Berlin.
fn fixed_now() -> jiff::ZonedDateTime {
    zoned(&berlin(), jiff::civil::date(2026, 10, 21).at(12, 0, 0, 0))
}

fn fixed_backend() -> crate::backend::MockBackend {
    crate::backend::MockBackend::seeded_at_in(&berlin(), jiff::civil::date(2026, 10, 21))
}

fn week() -> SignedDuration {
    SignedDuration::from_hours(7 * 24)
}

#[tokio::test]
async fn an_event_drag_target_shows_the_title_and_not_the_id() {
    let app = crate::ui::test_support::dense_day_app(1, false).await;
    let target = CalendarHitTarget::ExistingEvent {
        event_id: "dense-0".into(),
    };
    assert_eq!(
        super::drag_target_label(&app, &target),
        "Target  event Dense event 0"
    );
}

#[tokio::test]
async fn drag_preview_renders_and_cancellation_removes_it_without_mutation() {
    let backend = fixed_backend();
    let calendars = backend.calendars().await.unwrap();
    let events = backend
        .events(
            fixed_now().timestamp() - week(),
            fixed_now().timestamp() + week(),
            &[],
        )
        .await
        .unwrap();
    let mut app = App::with_clock(
        Config::default(),
        Snapshot {
            calendars,
            events,
            authorization: AuthorizationStatus::FullAccess,
            updated_at: None,
        },
        Clock::Fixed(fixed_now()),
    );
    app.zoom = Zoom::Days(1);
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    let original_events = app.snapshot.events.clone();
    assert!(app.start_drag_session(
        event.id.clone(),
        CalendarHitTarget::ExistingEvent {
            event_id: event.id.clone(),
        },
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
        date: event.start.to_zoned_datetime(berlin()).date(),
        minute: 15 * 60,
    }));

    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let rendered = buffer::joined(terminal.backend().buffer());
    assert!(rendered.contains("Drag preview"));
    assert!(rendered.contains("Architecture review"));
    assert!(rendered.contains("From"));
    assert!(rendered.contains("Target"));
    assert_eq!(app.snapshot.events, original_events);

    app.cancel_drag_session();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let rendered = buffer::joined(terminal.backend().buffer());
    assert!(!rendered.contains("Drag preview"));
    assert_eq!(app.snapshot.events, original_events);
}

#[tokio::test]
async fn all_day_drag_preview_renders_floating_date_ranges() {
    let backend = fixed_backend();
    let calendars = backend.calendars().await.unwrap();
    let start = jiff::civil::date(2026, 10, 21);
    let mut event = backend
        .events(
            fixed_now().timestamp() - week(),
            fixed_now().timestamp() + week(),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .next()
        .unwrap();
    event.id = "preview-all-day".into();
    event.calendar_id = "personal".into();
    event.all_day = true;
    event.all_day_start_date = Some(start);
    event.all_day_end_date_exclusive = Some(start + SignedDuration::from_hours(2 * 24));
    let mut app = App::with_clock(
        Config::default(),
        Snapshot {
            calendars,
            events: vec![event.clone()],
            authorization: AuthorizationStatus::FullAccess,
            updated_at: None,
        },
        Clock::Fixed(fixed_now()),
    );
    app.zoom = Zoom::Month;
    app.active_date = start;
    assert!(app.start_drag_session(
        event.id.clone(),
        CalendarHitTarget::ExistingEvent { event_id: event.id },
    ));
    assert!(
        app.update_drag_preview(CalendarHitTarget::EmptyCalendarCell {
            date: start + SignedDuration::from_hours(4 * 24),
        })
    );

    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let rendered = buffer::joined(terminal.backend().buffer());
    assert!(rendered.contains("Drag preview"));
    assert!(rendered.contains(&format!(
        "From  [{start}, {})",
        start + SignedDuration::from_hours(2 * 24)
    )));
    assert!(rendered.contains(&format!(
        "To    [{}, {})",
        start + SignedDuration::from_hours(4 * 24),
        start + SignedDuration::from_hours(6 * 24)
    )));
    assert!(!rendered.contains("UTC"));
}

#[test]
fn the_preview_box_moves_to_the_bottom_when_a_ghost_lies_under_the_top_corner() {
    use ratatui::layout::Rect;
    let content = Rect::new(0, 1, 100, 30);
    let top = Rect::new(42, 1, 58, 7);
    assert_eq!(super::preview_area(content, &[]), Some(top));
    assert_eq!(
        super::preview_area(content, &[Rect::new(0, 3, 40, 1)]),
        Some(top)
    );
    assert_eq!(
        super::preview_area(content, &[Rect::new(80, 3, 12, 1)]),
        Some(Rect::new(42, 24, 58, 7))
    );
    assert_eq!(super::preview_area(Rect::new(0, 0, 31, 30), &[]), None);
}

#[tokio::test]
async fn a_timed_month_drag_names_the_target_date_and_the_kept_time() {
    let mut app = crate::ui::test_support::dense_day_app(1, false).await;
    app.zoom = Zoom::Month;
    let start = app.snapshot.events[0]
        .start
        .to_zoned_datetime(app.clock.zone());
    let date = start.date() + SignedDuration::from_hours(2 * 24);
    assert!(app.start_drag_session(
        "dense-0".into(),
        CalendarHitTarget::ExistingEvent {
            event_id: "dense-0".into(),
        },
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::EmptyCalendarCell { date }));

    let buffer = crate::ui::test_support::render_buffer(&mut app, 120, 40);
    let rendered = buffer::joined(&buffer);
    let expected = format!(
        "Target  {} {}",
        date.strftime("%a %-d %b"),
        start.strftime("%H:%M")
    );
    assert!(rendered.contains(&expected), "{rendered}");
}

#[tokio::test]
async fn a_month_target_names_the_new_start_and_not_the_grabbed_cell() {
    let app = crate::ui::test_support::dense_day_app(1, false).await;
    let start = app.snapshot.events[0].start;
    let local = start.to_zoned_datetime(app.clock.zone());
    // A grab on the second day of the event drops it one day before the cell.
    let target = CalendarHitTarget::EmptyCalendarCell {
        date: local.date() + SignedDuration::from_hours(24),
    };
    assert_eq!(
        super::timed_target_label(&app, &target, &start),
        format!(
            "Target  {} {}",
            local.strftime("%a %-d %b"),
            local.strftime("%H:%M")
        )
    );
}

#[tokio::test]
async fn a_target_outside_the_calendar_names_the_outside() {
    let app = crate::ui::test_support::dense_day_app(1, false).await;
    assert_eq!(
        super::drag_target_label(&app, &CalendarHitTarget::OutsideCalendar),
        "Target  outside calendar"
    );
}

#[tokio::test]
async fn an_area_below_32_columns_shows_no_preview_box() {
    let mut app = crate::ui::test_support::dense_day_app(1, false).await;
    app.zoom = Zoom::Days(1);
    assert!(app.start_drag_session(
        "dense-0".into(),
        CalendarHitTarget::ExistingEvent {
            event_id: "dense-0".into(),
        },
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
        date: app.active_date,
        minute: 15 * 60,
    }));
    let preview = app.drag_preview().expect("a moved drag gives a preview");
    let draw_at = |width: u16| {
        let mut terminal = Terminal::new(TestBackend::new(width, 10)).unwrap();
        terminal
            .draw(|frame| {
                super::draw_drag_preview(
                    frame,
                    &app,
                    Some(&preview),
                    ratatui::layout::Rect::new(0, 0, width, 10),
                    &[],
                );
            })
            .unwrap();
        buffer::joined(terminal.backend().buffer())
    };
    assert!(!draw_at(31).contains("Drag preview"));
    assert!(draw_at(32).contains("Drag preview"));
}

#[test]
fn the_drag_ghost_takes_the_accent() {
    let area = ratatui::layout::Rect::new(0, 0, 12, 1);
    let mut terminal = Terminal::new(TestBackend::new(12, 1)).unwrap();
    terminal
        .draw(|frame| super::draw_drag_ghost_rect(frame, "Meeting", area))
        .unwrap();
    let cell = &terminal.backend().buffer()[(0, 0)];
    assert_eq!(cell.bg, tuilibr::frame::accent());
    assert_eq!(cell.fg, ratatui::style::Color::Black);
}

#[tokio::test]
async fn a_time_slot_target_uses_the_configured_time_format() {
    let mut app = crate::ui::test_support::dense_day_app(1, false).await;
    let target = CalendarHitTarget::TimedSlot {
        date: jiff::civil::date(2026, 11, 18),
        minute: 14 * 60 + 30,
    };
    assert_eq!(
        super::drag_target_label(&app, &target),
        "Target  Wed 18 Nov 14:30"
    );
    app.config.time_format = "12h".into();
    assert_eq!(
        super::drag_target_label(&app, &target),
        "Target  Wed 18 Nov 2:30 PM"
    );
}
