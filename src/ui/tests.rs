use super::*;
use crate::{
    app::{FrameWork, Mode, take_work_count},
    hit_test::{CalendarHitGeometry, CalendarHitTarget},
    layout::TimelineLayout,
    ui::test_support::{august_27_mixed_event_app, dense_day_app},
};
use ratatui::{Terminal, backend::TestBackend};
use tuilibr::frame::buffer;

#[tokio::test]
async fn dense_snapshot_reaches_day_geometry_and_agenda_without_a_limit() {
    let mut app = dense_day_app(10, false).await;
    app.zoom = Zoom::Days(1);
    test_support::pin_half_hour_rows(&mut app);
    assert_eq!(app.snapshot.events.len(), 10);
    assert_eq!(app.visible_events().len(), 10);

    let Some(CalendarHitGeometry::Day(geometry)) =
        calendar_hit_geometry(&app, Rect::new(0, 0, 160, 60))
    else {
        panic!("day geometry must be available");
    };
    assert_eq!(geometry.event_regions.len(), 10);

    app.zoom = Zoom::Agenda;
    let mut terminal = Terminal::new(TestBackend::new(120, 60)).unwrap();
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = buffer::joined(terminal.backend().buffer());
    for index in 0..10 {
        assert!(
            contents.contains(&format!("Dense event {index}")),
            "{contents:?}"
        );
    }
}

#[tokio::test]
async fn a_selected_event_beyond_the_columns_of_its_day_keeps_a_box() {
    // Eleven days at 80 columns give narrow day cells. Twelve events at one time do not fit
    // into one column each, so some get no segment.
    let mut app = dense_day_app(12, false).await;
    app.zoom = Zoom::Days(11);
    test_support::pin_half_hour_rows(&mut app);
    let area = Rect::new(0, 0, 80, 40);
    for selected in 0..12 {
        app.selected_event = selected;
        let Some(CalendarHitGeometry::Week(geometry)) = run_frame(&mut app, area) else {
            panic!("week geometry must be available");
        };
        let id = app.selected_event_ref().unwrap().id.clone();
        assert!(
            geometry
                .event_regions
                .iter()
                .any(|region| region.event_id == id),
            "{id} has no box"
        );
    }
}

#[tokio::test]
async fn a_selected_event_without_columns_in_its_first_rows_keeps_its_whole_box() {
    // Twelve short events fill the columns of the first rows. The long selected event sorts
    // last there, so it has segments only after the short events end.
    let mut app = dense_day_app(13, false).await;
    app.zoom = Zoom::Days(11);
    test_support::pin_half_hour_rows(&mut app);
    for event in &mut app.snapshot.events[..12] {
        event.end = event.start + jiff::SignedDuration::from_mins(30);
    }
    app.snapshot.events[12].end =
        app.snapshot.events[12].start + jiff::SignedDuration::from_hours(2);
    app.selected_event = app
        .visible_events()
        .iter()
        .position(|event| event.id == "dense-12")
        .unwrap();
    let Some(CalendarHitGeometry::Week(geometry)) = run_frame(&mut app, Rect::new(0, 0, 80, 40))
    else {
        panic!("week geometry must be available");
    };
    let top_of = |selected: bool| {
        geometry
            .event_regions
            .iter()
            .filter(|region| (region.event_id == "dense-12") == selected)
            .map(|region| region.rect.y)
            .min()
    };
    assert!(top_of(false).is_some());
    assert_eq!(top_of(true), top_of(false));
}

#[tokio::test]
async fn the_help_scroll_stops_at_the_end_of_the_text() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = dense_day_app(1, false).await;
    app.handle_key(KeyEvent::new(KeyCode::Char('?'), KeyModifiers::NONE));
    let area = Rect::new(0, 0, 80, 24);
    for _ in 0..200 {
        sync_timeline_viewport(&mut app, area);
        app.handle_key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::NONE));
    }
    sync_timeline_viewport(&mut app, area);
    let Some(Modal::Help { scroll }) = app.modal() else {
        panic!("Help stays open");
    };
    let end = *scroll;
    let body = FrameLayout::new(area).body;
    assert_eq!(end, modals::help_scroll_limit(&app, body).unwrap());
    assert!(end > 0, "the help text does not fit into 80x24");
    // One `k` moves the text at once, because the offset stops at the last line.
    app.handle_key(KeyEvent::new(KeyCode::Char('k'), KeyModifiers::NONE));
    let Some(Modal::Help { scroll }) = app.modal() else {
        panic!("Help stays open");
    };
    assert_eq!(*scroll, end - 1);
}

#[tokio::test]
async fn an_untitled_event_shows_a_placeholder_in_every_view() {
    let mut app = dense_day_app(1, false).await;
    app.snapshot.events[0].title = String::new();
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    for view in [Zoom::Days(1), Zoom::Days(7), Zoom::Month, Zoom::Agenda] {
        app.zoom = view;
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = buffer::joined(terminal.backend().buffer());
        // The narrow month cell cuts the label after the time.
        assert!(contents.contains("(Untit"), "{view:?}: {contents}");
    }
}

#[tokio::test]
async fn auto_timeline_viewport_starts_at_the_day_start_and_keeps_manual_scroll() {
    let mut app = august_27_mixed_event_app().await;
    app.zoom = Zoom::Days(1);
    app.timeline_start_minute = 0;
    sync_timeline_viewport(&mut app, Rect::new(0, 0, 120, 32));
    assert_eq!(app.timeline_start_minute, 8 * 60);

    app.scroll_timeline(60);
    let manual = app.timeline_start_minute;
    sync_timeline_viewport(&mut app, Rect::new(0, 0, 120, 32));
    assert_eq!(app.timeline_start_minute, manual);

    // A scroll past the end stops where midnight is the last row, in the state too.
    app.scroll_timeline(13 * 60);
    sync_timeline_viewport(&mut app, Rect::new(0, 0, 120, 32));
    assert!(
        app.timeline_start_minute < 22 * 60,
        "{}",
        app.timeline_start_minute
    );
    let clamped = app.timeline_start_minute;
    sync_timeline_viewport(&mut app, Rect::new(0, 0, 120, 32));
    assert_eq!(app.timeline_start_minute, clamped);
}

#[tokio::test]
async fn the_frame_sync_zooms_in_when_the_level_no_longer_fits() {
    use crate::app::WorkerCommand;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Year;
    sync_timeline_viewport(&mut app, Rect::new(0, 0, 160, 50));
    assert_eq!(app.zoom, Zoom::Year);
    // The zoom moves in, and the sync gives the request of the new range for the worker.
    let (Some(AppCommand::Worker(WorkerCommand::EnsureRange(request))), _) =
        sync_timeline_viewport(&mut app, Rect::new(0, 0, 80, 24))
    else {
        panic!("a resize zoom must ask for the new range");
    };
    assert_eq!(app.zoom, Zoom::Fortnight);
    assert_eq!(request.start, app.view_range().0);
    assert_eq!(request.end, app.view_range().1);
    // A sync without a change asks for nothing.
    assert!(
        sync_timeline_viewport(&mut app, Rect::new(0, 0, 80, 24))
            .0
            .is_none()
    );
    // The zoom key reads the size of the last frame.
    app.handle_key(KeyEvent::new(KeyCode::Char('-'), KeyModifiers::NONE));
    assert_eq!(app.zoom, Zoom::Fortnight);
}

#[tokio::test]
async fn every_zoom_level_draws_its_own_title_and_content() {
    let mut app = dense_day_app(1, false).await;
    let area = Rect::new(0, 0, 160, 50);
    for (zoom, text) in [
        (Zoom::Agenda, " AGENDA  "),
        (Zoom::Days(3), " 3-DAY  "),
        (Zoom::Fortnight, " FORTNIGHT  "),
        (Zoom::Month, " MONTH  "),
        (Zoom::Year, " YEAR  "),
        (Zoom::Years, " YEARS  "),
    ] {
        app.zoom = zoom;
        sync_timeline_viewport(&mut app, area);
        let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = buffer::joined(terminal.backend().buffer());
        assert!(contents.contains(text), "{zoom:?}: {contents}");
    }
}

#[tokio::test]
async fn the_zoom_rule_and_the_time_grid_agree_on_the_day_levels_that_fit() {
    let mut app = dense_day_app(1, false).await;
    for (width, height) in [(80, 24), (120, 40)] {
        let frame = FrameLayout::new(Rect::new(0, 0, width, height));
        let content = content_inner(frame.body);
        for count in 1..=13 {
            app.zoom = Zoom::Days(count);
            let events = app.visible_events();
            let layout = TimelineLayout::new(&app, frame.body, &events).unwrap();
            assert_eq!(
                Zoom::Days(count).fits(content.width, content.height),
                layout.fits_width(),
                "Days({count}) at {width}x{height}"
            );
        }
    }
    // The widest day level at 80 columns, and the step above it.
    assert!(Zoom::Days(11).fits(78, 22) && !Zoom::Days(13).fits(78, 22));
    assert!(Zoom::Days(11).fits(118, 38));
}

/// Runs the three steps of one event loop frame and gives the hit geometry.
fn run_frame(app: &mut App, area: Rect) -> Option<CalendarHitGeometry> {
    let (_, view) = sync_timeline_viewport(app, area);
    let mut terminal = Terminal::new(TestBackend::new(area.width, area.height)).unwrap();
    terminal.draw(|frame| draw_view(frame, app, &view)).unwrap();
    calendar_hit_geometry_of(app, &view)
}

#[tokio::test]
async fn one_frame_computes_the_visible_events_the_time_grids_and_the_drag_preview_once() {
    let mut app = dense_day_app(3, false).await;
    let area = Rect::new(0, 0, 120, 40);
    for zoom in [Zoom::Days(7), Zoom::Fortnight] {
        app.zoom = zoom;
        assert!(app.start_drag_session(
            "dense-0".into(),
            CalendarHitTarget::ExistingEvent {
                event_id: "dense-0".into(),
            },
        ));
        assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
            date: app.active_date,
            minute: 14 * 60,
        }));
        take_work_count(FrameWork::VisibleEvents);
        take_work_count(FrameWork::TimelineLayout);
        take_work_count(FrameWork::DragPreview);

        let geometry = run_frame(&mut app, area);

        assert!(geometry.is_some(), "{zoom:?}");
        assert_eq!(take_work_count(FrameWork::VisibleEvents), 1, "{zoom:?}");
        assert_eq!(take_work_count(FrameWork::TimelineLayout), 1, "{zoom:?}");
        assert_eq!(take_work_count(FrameWork::DragPreview), 1, "{zoom:?}");
        app.cancel_drag_session();
    }
}

#[tokio::test]
async fn one_agenda_or_month_frame_computes_the_visible_events_once() {
    let mut app = dense_day_app(3, false).await;
    let area = Rect::new(0, 0, 120, 40);
    for zoom in [Zoom::Agenda, Zoom::Month] {
        app.zoom = zoom;
        for anchor in [AgendaAnchor::Today, AgendaAnchor::Selection] {
            app.agenda_anchor = anchor;
            take_work_count(FrameWork::VisibleEvents);

            run_frame(&mut app, area);

            assert_eq!(
                take_work_count(FrameWork::VisibleEvents),
                1,
                "{zoom:?} {anchor:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_month_frame_buckets_only_the_visible_events() {
    let mut app = dense_day_app(3, false).await;
    app.zoom = Zoom::Month;
    // 100 events one year later lie outside the grid. The bucket pass must not convert them.
    let template = app.snapshot.events[0].clone();
    for index in 0..100 {
        let mut event = template.clone();
        event.id = format!("later-{index}");
        event.start += jiff::SignedDuration::from_hours(24 * 365);
        event.end += jiff::SignedDuration::from_hours(24 * 365);
        app.snapshot.events.push(event);
    }
    take_work_count(FrameWork::MonthBucketEvents);

    let buffer = test_support::render_buffer(&mut app, 120, 40);

    assert_eq!(take_work_count(FrameWork::MonthBucketEvents), 3);
    assert!(buffer::joined(&buffer).contains("Dense"));
}

#[tokio::test]
async fn a_month_frame_with_a_drag_preview_computes_the_visible_events_once() {
    let mut app = dense_day_app(3, false).await;
    app.zoom = Zoom::Month;
    assert!(app.start_drag_session(
        "dense-0".into(),
        CalendarHitTarget::ExistingEvent {
            event_id: "dense-0".into(),
        },
    ));
    assert!(
        app.update_drag_preview(CalendarHitTarget::EmptyCalendarCell {
            date: app.active_date,
        })
    );
    take_work_count(FrameWork::VisibleEvents);

    run_frame(&mut app, Rect::new(0, 0, 120, 40));

    assert_eq!(take_work_count(FrameWork::VisibleEvents), 1);
}

#[tokio::test]
async fn one_month_frame_buckets_the_cell_events_once() {
    let mut app = dense_day_app(3, false).await;
    app.zoom = Zoom::Month;
    let area = Rect::new(0, 0, 120, 40);
    take_work_count(FrameWork::MonthBuckets);

    let geometry = run_frame(&mut app, area);

    assert!(matches!(geometry, Some(CalendarHitGeometry::Month(_))));
    assert_eq!(take_work_count(FrameWork::MonthBuckets), 1);
    assert_eq!(geometry, calendar_hit_geometry(&app, area));
}

#[tokio::test]
async fn one_year_frame_builds_each_layout_once() {
    let mut app = dense_day_app(3, false).await;
    let area = Rect::new(0, 0, 120, 40);
    for (zoom, work, other) in [
        (Zoom::Year, FrameWork::YearLayout, FrameWork::YearsLayout),
        (Zoom::Years, FrameWork::YearsLayout, FrameWork::YearLayout),
    ] {
        app.zoom = zoom;
        take_work_count(work);
        take_work_count(other);

        let geometry = run_frame(&mut app, area);

        assert!(match zoom {
            Zoom::Year => matches!(geometry, Some(CalendarHitGeometry::Year(_))),
            _ => matches!(geometry, Some(CalendarHitGeometry::Years(_))),
        });
        assert_eq!(take_work_count(work), 1);
        assert_eq!(take_work_count(other), 0);
        assert_eq!(geometry, calendar_hit_geometry(&app, area));
    }
}

#[tokio::test]
async fn one_time_grid_frame_paints_the_runs_of_each_day_once() {
    let mut app = dense_day_app(3, false).await;
    let area = Rect::new(0, 0, 120, 40);
    for (zoom, days) in [
        (Zoom::Days(1), 1),
        (Zoom::Days(7), 7),
        (Zoom::Fortnight, 14),
    ] {
        app.zoom = zoom;
        take_work_count(FrameWork::TimelineRuns);

        let geometry = run_frame(&mut app, area);

        assert!(geometry.is_some(), "{zoom:?}");
        assert_eq!(take_work_count(FrameWork::TimelineRuns), days, "{zoom:?}");
    }
}

#[tokio::test]
async fn the_shared_frame_view_gives_the_hit_geometry_of_a_fresh_layout() {
    let mut app = dense_day_app(3, true).await;
    for zoom in [Zoom::Days(1), Zoom::Days(7), Zoom::Fortnight] {
        app.zoom = zoom;
        for area in [Rect::new(0, 0, 80, 24), Rect::new(0, 0, 160, 50)] {
            let shared = run_frame(&mut app, area);
            assert_eq!(
                shared,
                calendar_hit_geometry(&app, area),
                "{zoom:?} at {area:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_resize_after_the_sync_draws_a_view_for_the_new_area() {
    let mut app = dense_day_app(3, false).await;
    app.zoom = Zoom::Days(3);
    let (_, view) = sync_timeline_viewport(&mut app, Rect::new(0, 0, 160, 50));
    let mut shared = Terminal::new(TestBackend::new(120, 40)).unwrap();
    shared.draw(|frame| draw_view(frame, &app, &view)).unwrap();
    let mut fresh = Terminal::new(TestBackend::new(120, 40)).unwrap();
    fresh.draw(|frame| draw(frame, &app)).unwrap();
    assert_eq!(
        buffer::joined(shared.backend().buffer()),
        buffer::joined(fresh.backend().buffer())
    );
}

#[tokio::test]
async fn a_frame_without_a_reader_of_the_visible_events_filters_no_events() {
    let mut app = dense_day_app(3, false).await;
    let area = Rect::new(0, 0, 160, 50);
    for zoom in [Zoom::Year, Zoom::Years] {
        app.zoom = zoom;
        take_work_count(FrameWork::VisibleEvents);
        run_frame(&mut app, area);
        assert_eq!(take_work_count(FrameWork::VisibleEvents), 0, "{zoom:?}");
    }

    app.zoom = Zoom::Days(7);
    app.open_calendar_manager();
    assert!(app.mode().is_calendar_manager());
    take_work_count(FrameWork::VisibleEvents);
    run_frame(&mut app, area);
    assert_eq!(
        take_work_count(FrameWork::VisibleEvents),
        0,
        "Calendar Manager"
    );
    assert_eq!(
        take_work_count(FrameWork::TimelineLayout),
        0,
        "Calendar Manager"
    );

    for (zoom, anchor) in [
        (Zoom::Agenda, AgendaAnchor::Today),
        (Zoom::Agenda, AgendaAnchor::Selection),
        (Zoom::Month, AgendaAnchor::Selection),
    ] {
        app.zoom = zoom;
        app.agenda_anchor = anchor;
        take_work_count(FrameWork::VisibleEvents);
        run_frame(&mut app, area);
        assert_eq!(
            take_work_count(FrameWork::VisibleEvents),
            0,
            "Calendar Manager over {zoom:?} {anchor:?}"
        );
    }
}

#[tokio::test]
async fn the_help_above_the_calendar_manager_keeps_the_manager_as_the_background() {
    let mut app = dense_day_app(3, false).await;
    app.zoom = Zoom::Days(7);
    app.open_calendar_manager();
    test_support::press(&mut app, crossterm::event::KeyCode::Char('?'));
    assert_eq!(app.mode(), Mode::Help);
    take_work_count(FrameWork::TimelineLayout);
    let buffer = test_support::render_buffer(&mut app, 160, 50);
    assert_eq!(take_work_count(FrameWork::TimelineLayout), 0);
    assert!(buffer::find(&buffer, "─ Calendars ").is_some());
    assert!(buffer::find(&buffer, "Keyboard Shortcuts").is_some());
}

#[tokio::test]
async fn the_event_form_shows_its_title_and_the_key_hint_in_the_bottom_border() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Agenda;
    let form = crate::app::EventForm::new(
        0,
        &app.snapshot.calendars,
        app.active_date,
        9 * 60,
        60,
        &app.clock,
    );
    app.enter_modal(Modal::Form(Box::new(form)));
    let buffer = test_support::render_buffer(&mut app, 120, 40);
    assert!(buffer::find(&buffer, "╭─ Create Event ─").is_some());
    let rows = buffer::rows(&buffer)
        .into_iter()
        .filter(|row| row.contains('╰'))
        .collect::<Vec<_>>();
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert!(
        rows[0].contains(" Tab field · Ctrl-S save · Esc cancel ─╯"),
        "{rows:?}"
    );
}

/// Opens each text input with the text "dense" and gives the overlays with their names.
fn text_inputs(app: &App) -> Vec<(&'static str, Modal)> {
    let mut form = crate::app::EventForm::new(
        0,
        &app.snapshot.calendars,
        app.active_date,
        9 * 60,
        60,
        &app.clock,
    );
    form.title = "dense".into();
    let mut calendar_form = crate::app::CalendarForm::new();
    calendar_form.title = "dense".into();
    let mut calendar_details = crate::app::CalendarDetailsForm::new(&app.snapshot.calendars[0]);
    calendar_details.name = "dense".into();
    let query = || crate::app::QueryList {
        query: "dense".into(),
        ..crate::app::QueryList::default()
    };
    vec![
        ("insert line", Modal::InsertLine("dense".into())),
        ("date jump", Modal::DateJump("dense".into())),
        ("search", Modal::Search(query())),
        ("palette", Modal::Palette(query())),
        ("event form", Modal::Form(Box::new(form))),
        ("calendar create", Modal::CalendarCreate(calendar_form)),
        (
            "calendar name",
            Modal::CalendarManager(crate::app::CalendarManagerFocus::Details(Box::new(
                calendar_details,
            ))),
        ),
    ]
}

#[tokio::test]
async fn each_dialog_box_shows_its_title_and_its_key_hint() {
    let mut app = dense_day_app(1, false).await;
    let mut read_only = crate::app::EventForm::new(
        0,
        &app.snapshot.calendars,
        app.active_date,
        9 * 60,
        60,
        &app.clock,
    );
    read_only.access = crate::app::FormAccess::ReadOnly { scroll: 0 };
    let mut modals = text_inputs(&app);
    // The Name field of the Calendar Manager lies in a pane, not in a dialog box. The insert
    // line and the date jump lie in the omnibox.
    modals.retain(|(name, _)| !["calendar name", "insert line", "date jump"].contains(name));
    modals.extend([
        ("help", Modal::Help { scroll: 0 }),
        ("view", Modal::Form(Box::new(read_only))),
    ]);
    for (name, modal) in modals {
        let (title, hint) = match name {
            "search" => ("Global Search", "↑↓ result · Enter show · Esc close"),
            "palette" => ("Command Palette", "↑↓ command · Enter run · Esc close"),
            "event form" => ("Create Event", "Tab field · Ctrl-S save · Esc cancel"),
            "calendar create" => (
                "Create Calendar",
                "Tab field · ←/→ source · Ctrl-S save · Esc cancel",
            ),
            "help" => ("Keyboard Shortcuts", "j/k scroll · Esc close"),
            "view" => ("Event", "j/k scroll · o open · Esc close"),
            _ => panic!("{name} has no expected title"),
        };
        app.close_all_modals();
        app.enter_modal(modal);
        let buffer = test_support::render_buffer(&mut app, 120, 40);
        assert!(
            buffer::find(&buffer, &format!("╭─ {title}")).is_some(),
            "{name}: {title}"
        );
        assert!(
            buffer::find(&buffer, &format!(" {hint} ─╯")).is_some(),
            "{name}: {hint}"
        );
    }
}

#[tokio::test]
async fn each_text_input_puts_the_terminal_cursor_after_its_text() {
    let mut app = dense_day_app(1, false).await;
    for (name, modal) in text_inputs(&app) {
        app.close_all_modals();
        app.enter_modal(modal);
        let area = Rect::new(0, 0, 120, 40);
        let (_, view) = sync_timeline_viewport(&mut app, area);
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal
            .draw(|frame| draw_view(frame, &app, &view))
            .unwrap();
        let cursor = terminal.get_cursor_position().unwrap();
        let buffer = terminal.backend().buffer();
        let before = (1..=5)
            .rev()
            .map(|offset| buffer[(cursor.x - offset, cursor.y)].symbol())
            .collect::<String>();
        assert_eq!(before, "dense", "{name}");
        assert_eq!(buffer[(cursor.x, cursor.y)].symbol(), " ", "{name}");
    }
}

/// Opens a new event form with the focus on `field`, lets `change` fill it, and renders it at
/// 120x40.
async fn render_form_at(
    field: crate::app::FormField,
    change: impl FnOnce(&mut crate::app::EventForm),
) -> Terminal<TestBackend> {
    let mut app = dense_day_app(1, false).await;
    let mut form = crate::app::EventForm::new(
        0,
        &app.snapshot.calendars,
        app.active_date,
        9 * 60,
        60,
        &app.clock,
    );
    change(&mut form);
    form.selected = form
        .visible_fields()
        .iter()
        .position(|visible| *visible == field)
        .unwrap();
    app.enter_modal(Modal::Form(Box::new(form)));
    let (_, view) = sync_timeline_viewport(&mut app, Rect::new(0, 0, 120, 40));
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    terminal
        .draw(|frame| draw_view(frame, &app, &view))
        .unwrap();
    terminal
}

/// Gives the text of `columns` cells from `x` in row `y`.
fn cells(buffer: &ratatui::buffer::Buffer, x: u16, y: u16, columns: u16) -> String {
    (x..x + columns)
        .map(|column| buffer[(column, y)].symbol())
        .collect()
}

#[tokio::test]
async fn a_one_row_field_shows_line_breaks_and_keeps_the_cursor_aligned() {
    let mut terminal = render_form_at(crate::app::FormField::Location, |form| {
        form.location = "one\ntwo\nend".into();
    })
    .await;
    let cursor = terminal.get_cursor_position().unwrap();
    let row = cells(terminal.backend().buffer(), cursor.x - 11, cursor.y, 11);
    assert_eq!(row, "one⏎two⏎end");
}

#[tokio::test]
async fn the_notes_box_shows_the_last_three_rows_with_the_cursor_at_the_end() {
    let mut terminal = render_form_at(crate::app::FormField::Notes, |form| {
        form.notes = "one\ntwo\nthree\nfour\nend".into();
    })
    .await;
    let cursor = terminal.get_cursor_position().unwrap();
    let buffer = terminal.backend().buffer();
    let x = cursor.x - 3;
    assert_eq!(cells(buffer, x, cursor.y, 4), "end ");
    assert_eq!(cells(buffer, x, cursor.y - 1, 4), "four");
    assert_eq!(cells(buffer, x, cursor.y - 2, 5), "three");
    assert!(buffer::find(buffer, "two").is_none());
}

#[tokio::test]
async fn the_notes_box_without_the_focus_shows_the_start_of_the_note() {
    // The edit form puts the cursor of the Notes at the end of the text.
    let terminal = render_form_at(crate::app::FormField::Title, |form| {
        form.notes = "first\nsecond\nthird\nfourth\nfifth".into();
    })
    .await;
    let buffer = terminal.backend().buffer();
    let (x, y) = buffer::find(buffer, "Notes:").unwrap();
    let value_x = x + 16;
    assert_eq!(cells(buffer, value_x, y, 5), "first");
    assert_eq!(cells(buffer, value_x, y + 1, 6), "second");
    assert_eq!(cells(buffer, value_x, y + 2, 5), "third");
    assert!(buffer::find(buffer, "fifth").is_none());
}

#[tokio::test]
async fn the_notes_box_wraps_a_long_note_and_scrolls_to_the_cursor() {
    let note = format!("START {}END", "lorem ipsum ".repeat(40));
    let mut terminal = render_form_at(crate::app::FormField::Notes, |form| {
        form.notes = note.as_str().into();
        form.notes.move_start();
    })
    .await;
    let cursor = terminal.get_cursor_position().unwrap();
    let buffer = terminal.backend().buffer();
    // The cursor at the start of the text scrolls the box to its first row.
    assert_eq!(cells(buffer, cursor.x, cursor.y, 6), "START ");
    for row in 1..3 {
        let text = cells(buffer, cursor.x, cursor.y + row, 5);
        assert!(text == "lorem" || text == "ipsum", "row {row}: {text}");
    }
    assert!(buffer::find(buffer, "END").is_none());
    // The row below the box is the next field, not a fourth row of the note.
    let below = cells(buffer, cursor.x, cursor.y + 3, 5);
    assert!(below != "lorem" && below != "ipsum", "{below}");
}

/// The text of row `y` of a 120x40 frame. Row 38 is the bar, row 39 the omnibox.
fn frame_row(app: &mut App, y: u16) -> String {
    let buffer = test_support::render_buffer(app, 120, 40);
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol().to_owned())
        .collect()
}

/// The text of the omnibox row of a 120x40 frame.
fn footer_row(app: &mut App) -> String {
    frame_row(app, 39)
}

#[tokio::test]
async fn each_question_takes_the_omnibox_row_and_leaves_the_bar_and_the_view_visible() {
    let mut app = dense_day_app(2, false).await;
    app.zoom = Zoom::Days(1);
    let cases = [
        (
            Modal::DiscardConfirm,
            "unsaved changes  y save  n discard  esc keep editing",
        ),
        (
            Modal::Delete(crate::app::DeleteFlow {
                event_id: "dense-1".into(),
                recurrence_scope: None,
            }),
            "delete “Dense event 1”  y delete  esc keep",
        ),
        (
            Modal::Delete(crate::app::DeleteFlow {
                event_id: "dense-0".into(),
                recurrence_scope: Some(crate::model::RecurrenceMutationScope::FutureEvents),
            }),
            "delete “Dense event 0” (this and future)  y delete  esc keep",
        ),
        (
            Modal::RecurringScope(crate::app::RecurringMutation {
                event_id: "dense-0".into(),
                action: crate::app::RecurrenceMutationAction::Edit,
            }),
            "edit recurring event  1 this occurrence  2 this and future  esc cancel",
        ),
    ];
    for (modal, expected) in cases {
        app.close_all_modals();
        app.enter_modal(modal);
        let row = footer_row(&mut app);
        assert!(row.trim_end() == expected, "{row:?}");
        assert!(!row.contains("CONFIRM"), "{row:?}");
        let bar = frame_row(&mut app, 38);
        assert!(bar.starts_with(" CONFIRM "), "{bar:?}");
    }
    // The editor under the discard question stays drawn.
    let form = crate::app::EventForm::new(
        0,
        &app.snapshot.calendars,
        app.active_date,
        9 * 60,
        60,
        &app.clock,
    );
    app.close_all_modals();
    app.enter_modal(Modal::Form(Box::new(form)));
    app.enter_modal(Modal::DiscardConfirm);
    let buffer = test_support::render_buffer(&mut app, 120, 40);
    assert!(buffer::find(&buffer, "╭─ Create Event").is_some());
    assert!(footer_row(&mut app).starts_with("unsaved changes"));
    app.close_all_modals();
    // The grid above the row stays.
    let buffer = test_support::render_buffer(&mut app, 120, 40);
    assert!(buffer::find(&buffer, "Dense event").is_some());
}
