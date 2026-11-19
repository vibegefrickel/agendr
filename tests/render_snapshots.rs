//! Render snapshots of every zoom level and every modal. A refactor of `app` and `ui` must keep them.
//!
//! The fixture fixes the clock (`Clock::Fixed`) in Europe/Berlin and seeds the mock events at
//! Berlin wall-clock times in January, a month without DST changes. The rendered text is then
//! the same on every machine. After an intended visual change, run `just snapshots`.

#![expect(
    unused_crate_dependencies,
    reason = "an integration test links every dependency of the package and uses only some"
)]
#![expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "the fixture helpers run only in the tests below, where a failed unwrap is the assertion"
)]

use agendr::app::{App, Clock, EventForm, FormField, Mode, UserAction, WorkerUpdate, Zoom};
use agendr::backend::{BackendState, CalendarBackend as _, MockBackend};
use agendr::config::Config;
use agendr::hit_test::CalendarHitTarget;
use agendr::model::{Attendee, AuthorizationStatus, Event, InvitationStatus, Snapshot};
use chrono::{DateTime, Duration, NaiveDate, TimeZone as _};
use chrono_tz::{Europe::Berlin, Tz};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend, layout::Rect};

/// The fixed date of the fixture: a Wednesday in a month without DST changes.
const TODAY: NaiveDate = NaiveDate::from_ymd_opt(2026, 1, 14).expect("valid fixture date");

/// The terminal sizes of the level snapshots. A level renders only at the sizes that it fits.
const SIZES: [(u16, u16); 4] = [(80, 24), (120, 40), (200, 50), (40, 12)];

/// The fixed instant of the fixture clock, 10:30 in Europe/Berlin on `TODAY`.
fn fixture_now() -> DateTime<Tz> {
    Berlin
        .from_local_datetime(&TODAY.and_hms_opt(10, 30, 0).unwrap())
        .single()
        .unwrap()
}

/// Gives a deterministic time zone name to fixture data, in place of the zone of the machine.
fn with_fixed_zone(mut event: Event) -> Event {
    event.time_zone = "Europe/Berlin".into();
    event
}

/// Builds an all-day event with trusted dates, which no time zone can move.
fn all_day(template: &Event, id: &str, title: &str, start: NaiveDate, days: i64) -> Event {
    let mut event = template.clone();
    id.clone_into(&mut event.id);
    event.provider_id = Some(id.to_owned());
    title.clone_into(&mut event.title);
    "personal".clone_into(&mut event.calendar_id);
    event.all_day = true;
    event.all_day_start_date = Some(start);
    event.all_day_end_date_exclusive = Some(start + Duration::days(days));
    event.start = start.and_hms_opt(0, 0, 0).unwrap().and_utc();
    event.end = (start + Duration::days(days))
        .and_hms_opt(0, 0, 0)
        .unwrap()
        .and_utc();
    event.recurrence = vec![];
    event.has_recurrence = false;
    event.alarms = vec![];
    event
}

/// Loads the calendars and events of `backend` into a snapshot that is two minutes old.
fn snapshot_of(backend: &MockBackend, extra_all_day: bool) -> Snapshot {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let now = fixture_now().to_utc();
    let (calendars, events) = runtime.block_on(async {
        let calendars = backend.calendars().await.unwrap();
        let events = backend
            .events(now - Duration::days(60), now + Duration::days(60), &[])
            .await
            .unwrap();
        (calendars, events)
    });
    let mut events: Vec<Event> = events.into_iter().map(with_fixed_zone).collect();
    if extra_all_day && let Some(template) = events.first().cloned() {
        events.push(all_day(
            &template,
            "fixture-conference",
            "Conference",
            TODAY - Duration::days(1),
            3,
        ));
        events.push(all_day(
            &template,
            "fixture-offsite",
            "Company offsite",
            TODAY + Duration::days(7),
            1,
        ));
    }
    Snapshot {
        calendars,
        events,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(now - Duration::minutes(2)),
    }
}

/// Builds a connected app with the mock events, the fixed clock and `zoom`.
fn fixture(zoom: Zoom) -> App {
    let backend = MockBackend::seeded_at_in(&Berlin, TODAY);
    let mut app = App::with_clock(
        Config::default(),
        snapshot_of(&backend, true),
        Clock::Fixed(fixture_now()),
    );
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let (capabilities, sources) = runtime.block_on(async {
        (
            backend.calendar_capabilities().await.unwrap(),
            backend.calendar_sources().await.unwrap(),
        )
    });
    app.apply_update(WorkerUpdate::BackendState(BackendState::Connected));
    app.apply_update(WorkerUpdate::CalendarCapabilities(capabilities));
    app.apply_update(WorkerUpdate::CalendarSources(sources));
    zoom_to(&mut app, zoom);
    settle_range(&mut app);
    app
}

/// Steps the zoom with the zoom actions until it reaches `zoom`. No step reaches `Days(1)`, so
/// that level is set directly.
fn zoom_to(app: &mut App, zoom: Zoom) {
    if zoom == Zoom::Days(1) {
        app.zoom = zoom;
        app.visible_range_request();
        return;
    }
    let order = |level: Zoom| LEVEL_ORDER.iter().position(|candidate| *candidate == level);
    while app.zoom != zoom {
        let action = if order(app.zoom) < order(zoom) {
            UserAction::ZoomOut
        } else {
            UserAction::ZoomIn
        };
        app.execute_action(action).unwrap();
    }
}

/// Every level that a zoom key reaches, from the closest to the widest.
const LEVEL_ORDER: [Zoom; 10] = [
    Zoom::Agenda,
    Zoom::Days(3),
    Zoom::Days(5),
    Zoom::Days(7),
    Zoom::Days(9),
    Zoom::Days(11),
    Zoom::Fortnight,
    Zoom::Month,
    Zoom::Year,
    Zoom::Years,
];

/// Marks the visible range as loaded, as the worker does after a fetch.
fn settle_range(app: &mut App) {
    app.apply_update(WorkerUpdate::RangeLoaded(app.visible_range_request_id));
}

/// Draws `app` into a `width` x `height` test terminal and returns the cell symbols, row by row.
fn render(app: &mut App, width: u16, height: u16) -> String {
    let (_, view) = agendr::ui::sync_timeline_viewport(app, Rect::new(0, 0, width, height));
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| agendr::ui::draw_view(frame, app, &view))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let mut output = String::new();
    for y in 0..buffer.area.height {
        for x in 0..buffer.area.width {
            output.push_str(buffer[(x, y)].symbol());
        }
        output.push('\n');
    }
    output
}

/// Draws `app` as `render` does and adds a last line with the terminal cursor position.
fn render_with_cursor(app: &mut App, width: u16, height: u16) -> String {
    let (_, view) = agendr::ui::sync_timeline_viewport(app, Rect::new(0, 0, width, height));
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| agendr::ui::draw_view(frame, app, &view))
        .unwrap();
    let cursor = terminal.get_cursor_position().unwrap();
    format!(
        "{}cursor at column {}, row {}\n",
        render(app, width, height),
        cursor.x,
        cursor.y
    )
}

/// Sends one key without modifiers.
fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

/// Sends each character of `text` as a key.
fn type_text(app: &mut App, text: &str) {
    for character in text.chars() {
        press(app, KeyCode::Char(character));
    }
}

/// Moves the selection with `j` until it reaches the event with `title`.
fn select(app: &mut App, title: &str) {
    for _ in 0..20 {
        if app
            .selected_event_ref()
            .is_some_and(|event| event.title == title)
        {
            return;
        }
        press(app, KeyCode::Char('j'));
    }
    panic!("the fixture has no selectable event {title:?}");
}

/// Moves the focus of the event form to `field`.
fn focus_field(app: &mut App, field: FormField) {
    for _ in 0..30 {
        if app.event_form().is_some_and(|form| form.field() == field) {
            return;
        }
        press(app, KeyCode::Tab);
    }
    panic!("the event form has no field {field:?}");
}

/// The levels of the snapshots with their names.
const LEVELS: [(Zoom, &str); 8] = [
    (Zoom::Agenda, "agenda"),
    (Zoom::Days(3), "days3"),
    (Zoom::Days(7), "days7"),
    (Zoom::Days(11), "days11"),
    (Zoom::Fortnight, "fortnight"),
    (Zoom::Month, "month"),
    (Zoom::Year, "year"),
    (Zoom::Years, "years"),
];

#[test]
fn levels_at_all_sizes() {
    for (zoom, level_name) in LEVELS {
        for (width, height) in SIZES {
            let mut app = fixture(zoom);
            let screen = render(&mut app, width, height);
            // Without the sidebar, the content is 2 columns narrower (the block padding) and 2
            // rows lower (the footer) than the frame.
            if zoom.fits(width - 2, height - 2) {
                assert_eq!(app.zoom, zoom);
                let name = format!("{level_name}_{width}x{height}");
                insta::assert_snapshot!(name, screen);
            } else {
                // A level that does not fit zooms in before the draw.
                assert_ne!(app.zoom, zoom, "{level_name} at {width}x{height}");
            }
        }
    }
}

#[test]
fn year_at_its_smallest_terminal() {
    // The Year fits a content of 68x33, which is a 70x35 terminal without the sidebar.
    let mut app = fixture(Zoom::Year);
    assert!(Zoom::Year.fits(68, 33));
    assert!(!Zoom::Year.fits(67, 33));
    assert!(!Zoom::Year.fits(68, 32));
    let screen = render(&mut app, 70, 35);
    assert_eq!(app.zoom, Zoom::Year);
    insta::assert_snapshot!("year_70x35", screen);
}

#[test]
fn levels_with_the_sidebar() {
    for (zoom, level_name) in LEVELS {
        let mut app = fixture(zoom);
        press(&mut app, KeyCode::Char('c'));
        press(&mut app, KeyCode::Esc);
        assert!(app.sidebar_visible);
        assert_eq!(app.mode(), Mode::Normal);
        let name = format!("{level_name}_sidebar_120x40");
        insta::assert_snapshot!(name, render(&mut app, 120, 40));
    }
}

#[test]
fn calendars_sidebar() {
    let mut app = fixture(Zoom::Days(7));
    press(&mut app, KeyCode::Char('c'));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.mode(), Mode::Calendars);
    insta::assert_snapshot!("calendars_sidebar_120x40", render(&mut app, 120, 40));
}

/// Opens the Calendar Manager with `gc`.
fn calendar_manager() -> App {
    let mut app = fixture(Zoom::Days(7));
    press(&mut app, KeyCode::Char('g'));
    press(&mut app, KeyCode::Char('c'));
    assert_eq!(app.mode(), Mode::CalendarManager);
    app
}

#[test]
fn calendar_manager_modes() {
    let mut app = calendar_manager();
    insta::assert_snapshot!("calendar_manager_120x40", render(&mut app, 120, 40));

    let mut app = calendar_manager();
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.mode(), Mode::CalendarManagerDetails);
    insta::assert_snapshot!("calendar_manager_details_120x40", render(&mut app, 120, 40));

    let mut app = calendar_manager();
    press(&mut app, KeyCode::Char('c'));
    assert_eq!(app.mode(), Mode::CalendarCreate);
    type_text(&mut app, "Side project");
    insta::assert_snapshot!("calendar_create_120x40", render(&mut app, 120, 40));

    let mut app = calendar_manager();
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(app.mode(), Mode::CalendarRename);
    type_text(&mut app, " 2");
    insta::assert_snapshot!("calendar_rename_120x40", render(&mut app, 120, 40));

    let mut app = calendar_manager();
    press(&mut app, KeyCode::Char('C'));
    assert_eq!(app.mode(), Mode::CalendarColor);
    insta::assert_snapshot!("calendar_color_120x40", render(&mut app, 120, 40));

    let mut app = calendar_manager();
    for _ in 0..3 {
        press(&mut app, KeyCode::Char('j'));
    }
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.mode(), Mode::CalendarDeleteConfirm);
    insta::assert_snapshot!("calendar_delete_confirm_120x40", render(&mut app, 120, 40));
}

#[test]
fn insert_line_with_input() {
    let mut app = fixture(Zoom::Days(7));
    press(&mut app, KeyCode::Char('i'));
    assert_eq!(app.mode(), Mode::InsertLine);
    type_text(&mut app, "14:00 Stand-up @ Room 3");
    insta::assert_snapshot!("insert_line_120x40", render(&mut app, 120, 40));
    insta::assert_snapshot!("insert_line_80x24", render(&mut app, 80, 24));
}

#[test]
fn long_text_fields_scroll_to_the_cursor() {
    let mut app = fixture(Zoom::Days(7));
    press(&mut app, KeyCode::Char('i'));
    type_text(
        &mut app,
        "14:00 Quarterly planning review with the whole product team @ Room 3 / Bring the roadmap",
    );
    insta::assert_snapshot!(
        "insert_line_long_80x24",
        render_with_cursor(&mut app, 80, 24)
    );
    // Each key draws a frame in the app, so the window moves with the cursor.
    for _ in 0..70 {
        press(&mut app, KeyCode::Left);
        render(&mut app, 80, 24);
    }
    insta::assert_snapshot!(
        "insert_line_long_cursor_moved_80x24",
        render_with_cursor(&mut app, 80, 24)
    );

    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('n'));
    type_text(
        &mut app,
        "Quarterly planning review with the whole product team and the design guild",
    );
    insta::assert_snapshot!(
        "form_long_title_80x24",
        render_with_cursor(&mut app, 80, 24)
    );
}

/// Gives an attendee with `name`, `status` and the role of a required person.
fn attendee(name: &str, status: InvitationStatus) -> Attendee {
    Attendee {
        name: name.into(),
        email: format!("{}@example.com", name.to_lowercase()),
        status,
        role: "required".into(),
        participant_type: "person".into(),
        ..Attendee::default()
    }
}

/// Opens the read-only editor of Architecture review after `change` edits the event. Its
/// calendar loses the write permission.
fn read_only_review(change: impl FnOnce(&mut Event)) -> App {
    let mut app = fixture(Zoom::Days(1));
    let event = app
        .snapshot
        .events
        .iter_mut()
        .find(|event| event.title == "Architecture review")
        .unwrap();
    change(event);
    let calendar_id = event.calendar_id.clone();
    for calendar in &mut app.snapshot.calendars {
        if calendar.id == calendar_id {
            calendar.is_writable = false;
        }
    }
    select(&mut app, "Architecture review");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.mode(), Mode::View);
    assert!(app.event_form().is_some_and(EventForm::is_read_only));
    app
}

#[test]
fn read_only_editor_with_organizer_attendees_and_url() {
    let mut app = read_only_review(|event| {
        event.url = "https://example.com/review".into();
        event.organizer = Some(attendee("Ada", InvitationStatus::Accepted));
        event.attendees = vec![
            attendee("Grace", InvitationStatus::Tentative),
            attendee("Linus", InvitationStatus::Declined),
        ];
    });
    insta::assert_snapshot!("form_read_only_people_120x40", render(&mut app, 120, 40));
    insta::assert_snapshot!("form_read_only_people_80x24", render(&mut app, 80, 24));
}

#[test]
fn read_only_editor_with_notes_of_three_lines() {
    let mut app = read_only_review(|event| {
        event.notes = "Dial-in: +49 30 1234567, PIN 4711\n\nBring the slides of the last review \
                       and the open questions of the architecture board for the next planning."
            .into();
    });
    insta::assert_snapshot!("form_read_only_notes_120x40", render(&mut app, 120, 40));
    insta::assert_snapshot!("form_read_only_notes_80x24", render(&mut app, 80, 24));
}

#[test]
fn search_with_a_query_and_results() {
    let mut app = fixture(Zoom::Days(7));
    press(&mut app, KeyCode::Char('/'));
    assert_eq!(app.mode(), Mode::Search);
    type_text(&mut app, "re");
    assert!(!app.search_results().is_empty());
    insta::assert_snapshot!("search_120x40", render(&mut app, 120, 40));
}

#[test]
fn palette() {
    let mut app = fixture(Zoom::Days(7));
    press(&mut app, KeyCode::Char(':'));
    assert_eq!(app.mode(), Mode::Palette);
    insta::assert_snapshot!("palette_120x40", render(&mut app, 120, 40));
    type_text(&mut app, "view");
    insta::assert_snapshot!("palette_query_120x40", render(&mut app, 120, 40));
}

#[test]
fn date_jump() {
    let mut app = fixture(Zoom::Days(7));
    app.execute_action(UserAction::OpenDateJump);
    assert_eq!(app.mode(), Mode::DateJump);
    type_text(&mut app, "2026-02-01");
    insta::assert_snapshot!("date_jump_120x40", render(&mut app, 120, 40));
}

#[test]
fn create_form() {
    let mut app = fixture(Zoom::Days(7));
    press(&mut app, KeyCode::Char('n'));
    assert_eq!(app.mode(), Mode::Form);
    type_text(&mut app, "Design sync");
    insta::assert_snapshot!("form_create_120x40", render(&mut app, 120, 40));
    insta::assert_snapshot!("form_create_80x24", render(&mut app, 80, 24));

    focus_field(&mut app, FormField::Alarms);
    press(&mut app, KeyCode::Char('a'));
    press(&mut app, KeyCode::Enter);
    focus_field(&mut app, FormField::Recurrence);
    press(&mut app, KeyCode::Right);
    press(&mut app, KeyCode::Right);
    insta::assert_snapshot!(
        "form_create_alarm_recurrence_120x40",
        render(&mut app, 120, 40)
    );

    press(&mut app, KeyCode::Esc);
    assert_eq!(app.mode(), Mode::DiscardConfirm);
    insta::assert_snapshot!("discard_confirm_120x40", render(&mut app, 120, 40));
}

#[test]
fn edit_form_of_a_recurring_event() {
    let mut app = fixture(Zoom::Days(1));
    select(&mut app, "Team stand-up");
    press(&mut app, KeyCode::Char('e'));
    assert_eq!(app.mode(), Mode::RecurringEditScope);
    insta::assert_snapshot!("recurring_edit_scope_120x40", render(&mut app, 120, 40));
    press(&mut app, KeyCode::Char('1'));
    assert_eq!(app.mode(), Mode::Form);
    insta::assert_snapshot!("form_edit_recurring_120x40", render(&mut app, 120, 40));
    focus_field(&mut app, FormField::Alarms);
    insta::assert_snapshot!("form_edit_alarms_120x40", render(&mut app, 120, 40));
    focus_field(&mut app, FormField::Recurrence);
    insta::assert_snapshot!("form_edit_recurrence_80x24", render(&mut app, 80, 24));
}

#[test]
fn delete_confirmations() {
    let mut app = fixture(Zoom::Days(1));
    select(&mut app, "Architecture review");
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.mode(), Mode::Delete);
    insta::assert_snapshot!("delete_120x40", render(&mut app, 120, 40));

    let mut app = fixture(Zoom::Days(1));
    select(&mut app, "Team stand-up");
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.mode(), Mode::RecurringDeleteScope);
    insta::assert_snapshot!("recurring_delete_scope_120x40", render(&mut app, 120, 40));
}

#[test]
fn help() {
    let mut app = fixture(Zoom::Days(7));
    press(&mut app, KeyCode::Char('?'));
    assert_eq!(app.mode(), Mode::Help);
    insta::assert_snapshot!("help_120x40", render(&mut app, 120, 40));
    insta::assert_snapshot!("help_80x24", render(&mut app, 80, 24));

    let mut app = calendar_manager();
    press(&mut app, KeyCode::Char('?'));
    assert_eq!(app.mode(), Mode::Help);
    insta::assert_snapshot!("calendar_manager_help_120x40", render(&mut app, 120, 40));
}

#[test]
fn status_line_error() {
    let mut app = fixture(Zoom::Days(7));
    app.apply_update(WorkerUpdate::Error("Calendar permission denied".into()));
    insta::assert_snapshot!("status_error_120x40", render(&mut app, 120, 40));
}

#[test]
fn backend_disconnected() {
    let mut app = fixture(Zoom::Days(7));
    app.apply_update(WorkerUpdate::BackendState(BackendState::Disconnected));
    insta::assert_snapshot!("backend_disconnected_120x40", render(&mut app, 120, 40));
}

#[test]
fn empty_calendar() {
    for (zoom, level_name) in LEVELS {
        let backend = MockBackend::empty();
        let mut app = App::with_clock(
            Config::default(),
            snapshot_of(&backend, false),
            Clock::Fixed(fixture_now()),
        );
        app.apply_update(WorkerUpdate::BackendState(BackendState::Connected));
        zoom_to(&mut app, zoom);
        settle_range(&mut app);
        let name = format!("empty_{level_name}_120x40");
        insta::assert_snapshot!(name, render(&mut app, 120, 40));
    }
}

#[test]
fn drag_preview() {
    let mut app = fixture(Zoom::Days(7));
    let event_id = "mock-review".to_owned();
    assert!(app.start_drag_session(
        event_id.clone(),
        CalendarHitTarget::ExistingEvent { event_id }
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
        date: TODAY + Duration::days(1),
        minute: 15 * 60,
    }));
    let screen = render(&mut app, 120, 40);
    assert!(screen.contains(" Drag preview "), "{screen}");
    insta::assert_snapshot!("drag_preview_days7_120x40", screen);
}

#[test]
fn drag_all_day_days7() {
    let mut app = fixture(Zoom::Days(7));
    let event_id = "fixture-conference".to_owned();
    assert!(app.start_drag_session(
        event_id.clone(),
        CalendarHitTarget::ExistingEvent { event_id }
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::AllDayRow {
        date: TODAY + Duration::days(1),
    }));
    insta::assert_snapshot!("drag_all_day_days7_120x40", render(&mut app, 120, 40));
}

#[test]
fn drag_month() {
    let mut app = fixture(Zoom::Month);
    let event_id = "fixture-offsite".to_owned();
    assert!(app.start_drag_session(
        event_id.clone(),
        CalendarHitTarget::ExistingEvent { event_id }
    ));
    assert!(
        app.update_drag_preview(CalendarHitTarget::EmptyCalendarCell {
            date: TODAY + Duration::days(9),
        })
    );
    insta::assert_snapshot!("drag_month_120x40", render(&mut app, 120, 40));
}

#[test]
fn drag_timed_month() {
    let mut app = fixture(Zoom::Month);
    let event_id = "mock-review".to_owned();
    assert!(app.start_drag_session(
        event_id.clone(),
        CalendarHitTarget::ExistingEvent { event_id }
    ));
    assert!(
        app.update_drag_preview(CalendarHitTarget::EmptyCalendarCell {
            date: TODAY + Duration::days(8),
        })
    );
    insta::assert_snapshot!("drag_timed_month_120x40", render(&mut app, 120, 40));
}
