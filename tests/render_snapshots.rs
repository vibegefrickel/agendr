//! Render snapshots of every view and every modal. A refactor of `app` and `ui` must keep them.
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

use agendr::app::{App, Clock, FormField, Mode, UserAction, View, WorkerUpdate};
use agendr::backend::{BackendState, CalendarBackend as _, MockBackend};
use agendr::config::Config;
use agendr::hit_test::CalendarHitTarget;
use agendr::model::{AuthorizationStatus, Event, Snapshot};
use chrono::{DateTime, Duration, NaiveDate, TimeZone as _};
use chrono_tz::{Europe::Berlin, Tz};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::{Terminal, backend::TestBackend, layout::Rect};

/// The fixed date of the fixture: a Wednesday in a month without DST changes.
const TODAY: NaiveDate = NaiveDate::from_ymd_opt(2026, 1, 14).expect("valid fixture date");

/// The terminal sizes of the view snapshots.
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

/// Builds a connected app with the mock events, the fixed clock and `view`.
fn fixture(view: View) -> App {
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
    app.execute_action(UserAction::ChangeView(view));
    settle_range(&mut app);
    app
}

/// Marks the visible range as loaded, as the worker does after a fetch.
fn settle_range(app: &mut App) {
    app.apply_update(WorkerUpdate::RangeLoaded(app.visible_range_request_id));
}

/// Draws `app` into a `width` x `height` test terminal and returns the cell symbols, row by row.
fn render(app: &mut App, width: u16, height: u16) -> String {
    agendr::ui::sync_timeline_viewport(app, Rect::new(0, 0, width, height));
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| agendr::ui::draw(frame, app)).unwrap();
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

/// Moves the selection with `j` until the event with `title` is selected.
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

/// Gives the view a snapshot name.
fn view_name(view: View) -> &'static str {
    match view {
        View::Day => "day",
        View::Week => "week",
        View::Month => "month",
        View::Agenda => "agenda",
    }
}

const VIEWS: [View; 4] = [View::Day, View::Week, View::Month, View::Agenda];

#[test]
fn views_at_all_sizes() {
    for view in VIEWS {
        for (width, height) in SIZES {
            let mut app = fixture(view);
            let name = format!("{}_{width}x{height}", view_name(view));
            insta::assert_snapshot!(name, render(&mut app, width, height));
        }
    }
}

#[test]
fn views_with_the_sidebar() {
    for view in VIEWS {
        let mut app = fixture(view);
        press(&mut app, KeyCode::Char('c'));
        press(&mut app, KeyCode::Esc);
        assert!(app.sidebar_visible);
        assert_eq!(app.mode(), Mode::Normal);
        let name = format!("{}_sidebar_120x40", view_name(view));
        insta::assert_snapshot!(name, render(&mut app, 120, 40));
    }
}

#[test]
fn calendars_sidebar() {
    let mut app = fixture(View::Week);
    press(&mut app, KeyCode::Char('c'));
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(app.mode(), Mode::Calendars);
    insta::assert_snapshot!("calendars_sidebar_120x40", render(&mut app, 120, 40));
}

/// Opens the Calendar Manager with `gc`.
fn calendar_manager() -> App {
    let mut app = fixture(View::Week);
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
fn quick_add_with_input() {
    let mut app = fixture(View::Week);
    press(&mut app, KeyCode::Char('a'));
    assert_eq!(app.mode(), Mode::QuickAdd);
    type_text(&mut app, "Lunch with Anna tomorrow 12:30");
    insta::assert_snapshot!("quick_add_120x40", render(&mut app, 120, 40));
    insta::assert_snapshot!("quick_add_80x24", render(&mut app, 80, 24));
}

#[test]
fn details_of_a_recurring_event() {
    let mut app = fixture(View::Day);
    select(&mut app, "Team stand-up");
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.mode(), Mode::Details);
    insta::assert_snapshot!("details_120x40", render(&mut app, 120, 40));
    insta::assert_snapshot!("details_80x24", render(&mut app, 80, 24));
}

#[test]
fn search_with_a_query_and_results() {
    let mut app = fixture(View::Week);
    press(&mut app, KeyCode::Char('/'));
    assert_eq!(app.mode(), Mode::Search);
    type_text(&mut app, "re");
    assert!(!app.search_results().is_empty());
    insta::assert_snapshot!("search_120x40", render(&mut app, 120, 40));
}

#[test]
fn palette() {
    let mut app = fixture(View::Week);
    press(&mut app, KeyCode::Char(':'));
    assert_eq!(app.mode(), Mode::Palette);
    insta::assert_snapshot!("palette_120x40", render(&mut app, 120, 40));
    type_text(&mut app, "view");
    insta::assert_snapshot!("palette_query_120x40", render(&mut app, 120, 40));
}

#[test]
fn date_jump() {
    let mut app = fixture(View::Week);
    app.execute_action(UserAction::OpenDateJump);
    assert_eq!(app.mode(), Mode::DateJump);
    type_text(&mut app, "2026-02-01");
    insta::assert_snapshot!("date_jump_120x40", render(&mut app, 120, 40));
}

#[test]
fn create_form() {
    let mut app = fixture(View::Week);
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
    let mut app = fixture(View::Day);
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
    let mut app = fixture(View::Day);
    select(&mut app, "Architecture review");
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.mode(), Mode::Delete);
    insta::assert_snapshot!("delete_120x40", render(&mut app, 120, 40));

    let mut app = fixture(View::Day);
    select(&mut app, "Team stand-up");
    press(&mut app, KeyCode::Char('d'));
    assert_eq!(app.mode(), Mode::RecurringDeleteScope);
    insta::assert_snapshot!("recurring_delete_scope_120x40", render(&mut app, 120, 40));
}

#[test]
fn help() {
    let mut app = fixture(View::Week);
    press(&mut app, KeyCode::Char('?'));
    assert_eq!(app.mode(), Mode::Help);
    insta::assert_snapshot!("help_120x40", render(&mut app, 120, 40));
    insta::assert_snapshot!("help_80x24", render(&mut app, 80, 24));
}

#[test]
fn status_line_error() {
    let mut app = fixture(View::Week);
    app.apply_update(WorkerUpdate::Error("Calendar permission denied".into()));
    insta::assert_snapshot!("status_error_120x40", render(&mut app, 120, 40));
}

#[test]
fn backend_disconnected() {
    let mut app = fixture(View::Week);
    app.apply_update(WorkerUpdate::BackendState(BackendState::Disconnected));
    insta::assert_snapshot!("backend_disconnected_120x40", render(&mut app, 120, 40));
}

#[test]
fn empty_calendar() {
    for view in VIEWS {
        let backend = MockBackend::empty();
        let mut app = App::with_clock(
            Config::default(),
            snapshot_of(&backend, false),
            Clock::Fixed(fixture_now()),
        );
        app.apply_update(WorkerUpdate::BackendState(BackendState::Connected));
        app.execute_action(UserAction::ChangeView(view));
        settle_range(&mut app);
        let name = format!("empty_{}_120x40", view_name(view));
        insta::assert_snapshot!(name, render(&mut app, 120, 40));
    }
}

#[test]
fn drag_preview() {
    let mut app = fixture(View::Week);
    let event_id = "mock-review".to_owned();
    assert!(app.start_drag_session(
        event_id.clone(),
        CalendarHitTarget::ExistingEvent { event_id }
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
        date: TODAY + Duration::days(1),
        minute: 15 * 60,
    }));
    assert!(app.drag_preview().is_some());
    insta::assert_snapshot!("drag_preview_week_120x40", render(&mut app, 120, 40));
}

#[test]
fn drag_all_day_week() {
    let mut app = fixture(View::Week);
    let event_id = "fixture-conference".to_owned();
    assert!(app.start_drag_session(
        event_id.clone(),
        CalendarHitTarget::ExistingEvent { event_id }
    ));
    assert!(app.update_drag_preview(CalendarHitTarget::AllDayRow {
        date: TODAY + Duration::days(1),
    }));
    insta::assert_snapshot!("drag_all_day_week_120x40", render(&mut app, 120, 40));
}

#[test]
fn drag_month() {
    let mut app = fixture(View::Month);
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
    let mut app = fixture(View::Month);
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
