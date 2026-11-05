use super::*;
use crate::{
    app::{
        EventMutation,
        event_form::EditorMode,
        palette::PaletteCommand,
        test_support::{FIXED_DAY, app_on_fixed_day, app_with_mock_events, event_mutation, key},
    },
    config::Config,
    hit_test::CalendarHitTarget,
    model::{EventSpan, EventTimeInput, Snapshot},
};
use chrono::{DateTime, Duration, TimeZone, Utc};
use crossterm::event::KeyEventKind;

#[tokio::test]
async fn keyboard_palette_and_details_dispatch_the_same_event_action() {
    let (mut keyboard, _) = app_with_mock_events().await;
    keyboard.selected_event = 0;
    keyboard.handle_key(key('e'));
    assert_eq!(keyboard.mode(), Mode::RecurringEditScope);

    let (mut palette, _) = app_with_mock_events().await;
    palette.selected_event = 0;
    palette.handle_key(key(':'));
    palette.execute_palette(PaletteCommand::EditEvent);
    assert_eq!(palette.mode(), Mode::RecurringEditScope);

    let (mut details, _) = app_with_mock_events().await;
    details.selected_event = 0;
    details.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    details.handle_key(key('e'));
    assert_eq!(details.mode(), Mode::RecurringEditScope);

    assert_eq!(keyboard.recurring_mutation(), palette.recurring_mutation());
    assert_eq!(keyboard.recurring_mutation(), details.recurring_mutation());
}

#[tokio::test]
async fn keyboard_palette_and_details_dispatch_the_same_delete_workflow() {
    // A single event takes each source to the delete confirmation, not to the scope question.
    let (mut keyboard, _) = app_with_mock_events().await;
    keyboard.selected_event = 1;
    let event_id = keyboard.selected_event_ref().unwrap().id.clone();
    keyboard.handle_key(key('d'));

    let (mut palette, _) = app_with_mock_events().await;
    palette.selected_event = 1;
    palette.handle_key(key(':'));
    palette.execute_palette(PaletteCommand::DeleteEvent);

    let (mut details, _) = app_with_mock_events().await;
    details.selected_event = 1;
    details.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    details.handle_key(key('d'));

    for app in [&keyboard, &palette, &details] {
        assert_eq!(app.mode(), Mode::Delete);
        let flow = app.delete_flow().unwrap();
        assert_eq!(flow.event_id, event_id);
        assert_eq!(flow.span(), EventSpan::ThisEvent);
        assert_eq!(flow.recurrence_scope, None);
    }
}

#[tokio::test]
async fn action_dispatcher_rejects_a_stale_event_identity() {
    let (mut app, _) = app_with_mock_events().await;
    app.execute_action(UserAction::DeleteEvent("removed-event".into()));

    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Event no longer exists")
    );

    let (mut app, _) = app_with_mock_events().await;
    let event = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap()
        .clone();
    app.snapshot
        .calendars
        .iter_mut()
        .find(|calendar| calendar.id == event.calendar_id)
        .unwrap()
        .is_writable = false;
    assert!(!app.start_drag_session(
        event.id.clone(),
        CalendarHitTarget::ExistingEvent { event_id: event.id },
    ));
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("This calendar is read-only")
    );
}

#[test]
fn help_is_modal_scrollable_and_does_not_leak_normal_mode_actions() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.handle_key(key('?'));
    assert_eq!(app.mode(), Mode::Help);
    app.handle_key(key('j'));
    assert_eq!(app.help_scroll(), Some(1));
    app.handle_key(KeyEvent::new(KeyCode::PageDown, KeyModifiers::NONE));
    assert!(app.help_scroll().is_some_and(|scroll| scroll >= 9));
    // `n` is a normal-mode command, not a Help action.
    app.handle_key(key('n'));
    assert_eq!(app.mode(), Mode::Help);
    assert!(app.event_form().is_none());
    app.handle_key(KeyEvent::new(KeyCode::End, KeyModifiers::NONE));
    assert_eq!(app.help_scroll(), Some(u16::MAX));
    app.handle_key(key('?'));
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn release_key_does_nothing() {
    let (mut app, _) = app_with_mock_events().await;
    let mut release = key('q');
    release.kind = KeyEventKind::Release;
    assert!(app.handle_key(release).is_none());
    assert!(!app.should_quit);
}

#[tokio::test]
async fn esc_cancels_drag_session() {
    let (mut app, _) = app_with_mock_events().await;
    app.selected_event = 0;
    let event_id = app.selected_event_ref().unwrap().id.clone();
    assert!(app.start_drag_session(
        event_id.clone(),
        CalendarHitTarget::ExistingEvent { event_id },
    ));
    assert!(app.drag_session.event_id.is_some());

    let esc = KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE);
    assert!(app.handle_key(esc).is_none());

    assert!(app.drag_session.event_id.is_none());
}

#[tokio::test]
async fn ctrl_c_quits_the_application() {
    let (mut app, _) = app_with_mock_events().await;
    let ctrl_c = KeyEvent::new(KeyCode::Char('c'), KeyModifiers::CONTROL);
    assert!(app.handle_key(ctrl_c).is_none());
    assert!(app.should_quit);
}

#[test]
fn help_responds_to_all_scroll_keys() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.handle_key(key('?'));
    let press = |code| KeyEvent::new(code, KeyModifiers::NONE);
    // Each step starts away from the limits, so a key that does nothing fails the step.
    let steps = [
        (key('j'), 1),
        (press(KeyCode::Down), 2),
        (press(KeyCode::PageDown), 10),
        (key('k'), 9),
        (press(KeyCode::Up), 8),
        (press(KeyCode::PageDown), 16),
        (press(KeyCode::PageUp), 8),
        (press(KeyCode::End), u16::MAX),
        (press(KeyCode::PageUp), u16::MAX - 8),
        (key('x'), u16::MAX - 8),
        (press(KeyCode::Home), 0),
    ];
    for (step, (pressed, scroll)) in steps.into_iter().enumerate() {
        app.handle_key(pressed);
        assert_eq!(app.help_scroll(), Some(scroll), "step {step}: {pressed:?}");
    }

    for close in [press(KeyCode::Esc), key('q'), key('?')] {
        app.reset_modals_to(Modal::Help { scroll: 0 });
        app.handle_key(close);
        assert_eq!(app.mode(), Mode::Normal, "{close:?} must close the help");
    }
}

#[tokio::test]
async fn g_prefix_goes_to_today_and_the_old_view_letters_change_no_zoom() {
    let mut app = app_on_fixed_day().await;
    app.active_date = FIXED_DAY + Duration::days(10);

    app.handle_key(key('g'));
    assert_eq!(app.pending_prefix, Some(KeyPrefix::G));
    assert!(matches!(
        app.handle_key(key('g')),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, FIXED_DAY);
    assert_eq!(app.pending_prefix, None);

    // The zoom replaced `gd`, `gw`, `gm` and `ga`. The letter only ends the prefix.
    let zoom = app.zoom;
    for character in ['w', 'm', 'a', 'd'] {
        app.handle_key(key('g'));
        assert!(
            matches!(
                app.handle_key(key(character)),
                Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
            ),
            "g {character} must only end the prefix"
        );
        assert_eq!(app.zoom, zoom, "g {character} must keep the zoom");
        assert_eq!(app.mode(), Mode::Normal, "g {character} must open nothing");
    }

    // An unknown second key ends the prefix. It does not run its own normal-mode action.
    app.handle_key(key('g'));
    assert!(matches!(
        app.handle_key(key('q')),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert!(!app.should_quit);
    assert_eq!(app.pending_prefix, None);
    assert_eq!(app.zoom, Zoom::Days(1));

    app.handle_key(key('g'));
    assert!(app.handle_key(key('c')).is_none());
    assert_eq!(app.mode(), Mode::CalendarManager);
}

#[tokio::test]
async fn brackets_focus_and_cycle_sidebar_calendars() {
    let mut empty = App::new(Config::default(), Snapshot::default());
    for character in ['[', ']'] {
        empty.handle_key(key(character));
        assert!(!empty.sidebar_visible, "{character} needs a calendar");
        assert_eq!(empty.mode(), Mode::Normal);
    }

    let mut app = app_on_fixed_day().await;
    let last = app.snapshot.calendars.len() - 1;
    assert!(last >= 2, "the test needs three calendars");

    app.handle_key(key('['));
    assert!(app.sidebar_visible);
    assert_eq!(app.mode(), Mode::Calendars);
    assert_eq!(app.selected_calendar, 0);

    for expected in [1, 2] {
        app.close_all_modals();
        app.handle_key(key(']'));
        assert_eq!(app.mode(), Mode::Calendars);
        assert_eq!(app.selected_calendar, expected);
    }

    app.selected_calendar = last;
    app.close_all_modals();
    app.handle_key(key(']'));
    assert_eq!(app.selected_calendar, last, "] stops at the last calendar");

    app.close_all_modals();
    app.handle_key(key('['));
    assert_eq!(app.selected_calendar, last - 1);
}

#[tokio::test]
async fn the_date_keys_of_each_zoom_level_move_the_active_date() {
    let mut app = app_on_fixed_day().await;
    let press = |code| KeyEvent::new(code, KeyModifiers::NONE);
    let cases = [
        (Zoom::Days(1), key('l'), 1),
        (Zoom::Days(1), key('h'), -1),
        (Zoom::Days(1), press(KeyCode::Right), 1),
        (Zoom::Days(1), press(KeyCode::Left), -1),
        (Zoom::Days(1), key('L'), 1),
        (Zoom::Days(1), key('H'), -1),
        (Zoom::Agenda, key('l'), 1),
        (Zoom::Agenda, key('L'), 1),
        (Zoom::Agenda, key('H'), -1),
        (Zoom::Days(3), key('L'), 3),
        (Zoom::Days(7), key('L'), 7),
        (Zoom::Days(7), key('H'), -7),
        (Zoom::Days(13), key('L'), 13),
        (Zoom::Fortnight, key('L'), 14),
        (Zoom::Fortnight, key('H'), -14),
        (Zoom::Fortnight, key('h'), -1),
        (Zoom::Fortnight, key('j'), 7),
        (Zoom::Fortnight, key('k'), -7),
        (Zoom::Month, key('j'), 7),
        (Zoom::Month, key('k'), -7),
        (Zoom::Month, press(KeyCode::Down), 7),
        (Zoom::Month, press(KeyCode::Up), -7),
        (Zoom::Year, key('l'), 1),
        (Zoom::Year, key('j'), 7),
        (Zoom::Year, press(KeyCode::Up), -7),
    ];
    for (view, pressed, days) in cases {
        app.zoom = view;
        app.active_date = FIXED_DAY;
        assert!(
            matches!(
                app.handle_key(pressed),
                Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
            ),
            "{view:?} {pressed:?} must load the new range"
        );
        assert_eq!(
            app.active_date,
            FIXED_DAY + Duration::days(days),
            "{view:?} {pressed:?}"
        );
    }

    app.zoom = Zoom::Days(1);
    app.active_date = FIXED_DAY;
    let start_minute = app.timeline_start_minute;
    app.handle_key(press(KeyCode::PageDown));
    assert_eq!(app.timeline_start_minute, start_minute + 120);
    app.handle_key(press(KeyCode::PageUp));
    assert_eq!(app.timeline_start_minute, start_minute);
}

#[tokio::test]
async fn selection_keys_move_the_event_selection_in_the_agenda() {
    let mut app = app_on_fixed_day().await;
    app.zoom = Zoom::Agenda;
    app.selected_event = 0;
    assert!(
        app.visible_events().len() >= 3,
        "the test needs three events"
    );
    let press = |code| KeyEvent::new(code, KeyModifiers::NONE);

    for (pressed, selected) in [
        (press(KeyCode::Down), 1),
        (key('j'), 2),
        (press(KeyCode::Up), 1),
        (key('k'), 0),
    ] {
        assert!(app.handle_key(pressed).is_none(), "{pressed:?}");
        assert_eq!(app.selected_event, selected, "{pressed:?}");
        assert_eq!(app.active_date, FIXED_DAY, "{pressed:?} keeps the date");
    }
}

#[tokio::test]
async fn all_day_events_come_first_in_the_selection_order_of_a_day() {
    let mut app = app_on_fixed_day().await;
    app.zoom = Zoom::Agenda;
    let (day_start, _) = app.view_range();
    // A timed event from the day before sorts by start before the all-day event, without the rule.
    app.snapshot.events[0].start = day_start - Duration::hours(2);
    app.snapshot.events[0].end = day_start + Duration::hours(1);
    let all_day = &mut app.snapshot.events[1];
    all_day.all_day = true;
    all_day.all_day_start_date = Some(FIXED_DAY);
    all_day.all_day_end_date_exclusive = FIXED_DAY.succ_opt();
    all_day.start = day_start;
    all_day.end = day_start + Duration::days(1);
    let early_id = app.snapshot.events[0].id.clone();
    let visible = app.visible_events();
    let first_timed = visible.iter().position(|event| !event.all_day).unwrap();
    assert!(visible[..first_timed].iter().all(|event| event.all_day));
    assert!(visible[first_timed..].iter().all(|event| !event.all_day));
    assert!(
        visible[first_timed..]
            .iter()
            .any(|event| event.id == early_id)
    );
}

/// Gives the new start and end of a timed event update.
fn updated_times(command: Option<AppCommand>) -> (DateTime<Utc>, DateTime<Utc>) {
    let Some(EventMutation::Update { event, .. }) = event_mutation(command) else {
        panic!("the key must update the event");
    };
    let EventTimeInput::Timed { start, end } = event.time else {
        panic!("the update must keep a timed event timed");
    };
    (start, end)
}

#[tokio::test]
async fn move_and_resize_keys_change_the_selected_event_time() {
    // Architecture review is 13:00 to 14:00 in Berlin (11:00 to 12:00 UTC).
    let utc = |day, hour, minute| Utc.with_ymd_and_hms(2026, 9, day, hour, minute, 0).unwrap();
    let alt = |character| KeyEvent::new(KeyCode::Char(character), KeyModifiers::ALT);
    let cases = [
        (alt('h'), (utc(9, 11, 0), utc(9, 12, 0))),
        (alt('l'), (utc(11, 11, 0), utc(11, 12, 0))),
        (alt('j'), (utc(10, 11, 15), utc(10, 12, 15))),
        (alt('k'), (utc(10, 10, 45), utc(10, 11, 45))),
        (key('J'), (utc(10, 11, 0), utc(10, 12, 15))),
        (key('K'), (utc(10, 11, 0), utc(10, 11, 45))),
    ];
    for (pressed, times) in cases {
        let mut app = app_on_fixed_day().await;
        assert!(app.select_visible_event_id("mock-review"));
        assert_eq!(app.config.event.move_step_minutes, 15);
        assert_eq!(updated_times(app.handle_key(pressed)), times, "{pressed:?}");
    }
}

#[tokio::test]
async fn refresh_retry_undo_and_redo_keys_dispatch_their_actions() {
    let mut app = app_on_fixed_day().await;
    assert!(matches!(
        app.handle_key(key('r')),
        Some(AppCommand::Worker(WorkerCommand::Refresh))
    ));
    assert!(matches!(
        app.handle_key(key('R')),
        Some(AppCommand::Worker(WorkerCommand::RefreshRange(_)))
    ));
    // The palette runs both actions too, so each action closes the overlays.
    for action in [UserAction::Refresh, UserAction::RetryVisibleRange] {
        app.handle_key(key(':'));
        assert!(app.execute_action(action.clone()).is_some(), "{action:?}");
        assert_eq!(app.mode(), Mode::Normal, "{action:?}");
    }

    assert!(app.handle_key(key('u')).is_none());
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Nothing to undo")
    );
    let ctrl_r = KeyEvent::new(KeyCode::Char('r'), KeyModifiers::CONTROL);
    assert!(app.handle_key(ctrl_r).is_none());
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Nothing to redo")
    );
}

#[tokio::test]
async fn details_modal_scrolls_and_closes() {
    let press = |code| KeyEvent::new(code, KeyModifiers::NONE);
    for close in [press(KeyCode::Esc), key('q')] {
        let mut app = app_on_fixed_day().await;
        assert!(app.select_visible_event_id("mock-review"));
        app.handle_key(press(KeyCode::Enter));
        assert_eq!(app.mode(), Mode::Details);
        assert_eq!(
            app.details_event_ref().map(|event| event.id.as_str()),
            Some("mock-review")
        );

        let steps = [
            (key('j'), 1),
            (press(KeyCode::Down), 2),
            (press(KeyCode::PageDown), 10),
            (key('k'), 9),
            (press(KeyCode::Up), 8),
            (press(KeyCode::PageDown), 16),
            (press(KeyCode::PageUp), 8),
            (key('x'), 8),
        ];
        for (pressed, scroll) in steps {
            assert!(app.handle_key(pressed).is_none(), "{pressed:?}");
            assert_eq!(app.detail_scroll(), Some(scroll), "{pressed:?}");
        }

        app.handle_key(close);
        assert_eq!(app.mode(), Mode::Normal, "{close:?} must close the details");
    }
}

/// Opens the details of Architecture review with the given URL and location.
async fn details_with_link(url: &str, location: &str) -> App {
    let mut app = app_on_fixed_day().await;
    let event = app
        .snapshot
        .events
        .iter_mut()
        .find(|event| event.id == "mock-review")
        .unwrap();
    event.url = url.into();
    event.location = location.into();
    assert!(app.select_visible_event_id("mock-review"));
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app
}

#[tokio::test]
async fn details_link_opens_url_or_location_or_reports_missing() {
    let mut app = details_with_link("https://example.com", "Berlin Mitte").await;
    assert!(matches!(
        app.handle_key(key('o')),
        Some(AppCommand::Worker(WorkerCommand::OpenUrl(url))) if url == "https://example.com"
    ));

    let mut app = details_with_link("  ", "Berlin Mitte").await;
    assert!(matches!(
        app.handle_key(key('o')),
        Some(AppCommand::Worker(WorkerCommand::OpenUrl(url)))
            if url == "https://maps.apple.com/?q=Berlin%20Mitte"
    ));

    let mut app = details_with_link("", " ").await;
    assert!(app.handle_key(key('o')).is_none());
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("This event has no URL or location to open")
    );
}

#[tokio::test]
async fn details_duplicate_opens_the_form() {
    let mut app = details_with_link("", "").await;
    assert!(app.handle_key(key('D')).is_none());
    assert_eq!(app.mode(), Mode::Form);
    assert_eq!(
        app.event_form().map(|form| &form.editor_mode),
        Some(&EditorMode::Duplicate {
            source_id: "mock-review".into()
        })
    );
}

/// Opens the search and types `query`.
fn type_search(app: &mut App, query: &str) {
    app.handle_key(key('/'));
    for character in query.chars() {
        app.handle_key(key(character));
    }
}

#[tokio::test]
async fn search_modal_edits_the_query_and_moves_the_selection() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key('/'));
    assert_eq!(app.mode(), Mode::Search);
    app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
    assert_eq!(app.mode(), Mode::Normal);

    type_search(&mut app, "fixture");
    let count = app.search_results().len();
    assert!(count >= 3, "the test needs three results, got {count}");
    let ctrl_x = KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL);
    app.handle_key(ctrl_x);
    assert_eq!(app.query_list().unwrap().query, "fixture");

    let press = |code, modifiers| KeyEvent::new(code, modifiers);
    for (pressed, selected) in [
        (press(KeyCode::Down, KeyModifiers::NONE), 1),
        (press(KeyCode::Tab, KeyModifiers::NONE), 2),
        (press(KeyCode::Up, KeyModifiers::NONE), 1),
        (press(KeyCode::BackTab, KeyModifiers::SHIFT), 0),
        // The selection stops at the first result. It does not wrap.
        (press(KeyCode::BackTab, KeyModifiers::SHIFT), 0),
    ] {
        app.handle_key(pressed);
        assert_eq!(app.query_list().unwrap().selected, selected, "{pressed:?}");
    }

    app.handle_key(press(KeyCode::Backspace, KeyModifiers::NONE));
    assert_eq!(app.query_list().unwrap().query, "fixtur");
}

#[tokio::test]
async fn search_enter_selects_the_result_in_the_agenda() {
    let mut app = app_on_fixed_day().await;
    app.active_date = FIXED_DAY + Duration::days(20);
    type_search(&mut app, "zzz");
    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(
        app.mode(),
        Mode::Search,
        "Enter without a result does nothing"
    );

    app.close_all_modals();
    type_search(&mut app, "Architecture");
    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(app.zoom, Zoom::Agenda);
    assert_eq!(app.active_date, FIXED_DAY);
    assert_eq!(
        app.selected_event_ref().map(|event| event.id.as_str()),
        Some("mock-review")
    );

    type_search(&mut app, "Architecture");
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT));
    assert_eq!(app.mode(), Mode::Details);
    assert_eq!(
        app.details_event_ref().map(|event| event.id.as_str()),
        Some("mock-review")
    );
}

#[tokio::test]
async fn search_enter_clears_the_selection_when_the_result_is_hidden() {
    let mut app = app_on_fixed_day().await;
    app.snapshot
        .calendars
        .iter_mut()
        .find(|calendar| calendar.id == "work")
        .unwrap()
        .enabled = false;
    type_search(&mut app, "Architecture");
    assert!(matches!(
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, FIXED_DAY);
    assert!(app.selected_event_ref().is_none());
}

/// Gives the row of `command` in the unfiltered palette.
fn palette_row(app: &App, command: PaletteCommand) -> usize {
    app.palette_entries()
        .iter()
        .position(|entry| entry.command == command)
        .unwrap()
}

#[tokio::test]
async fn palette_modal_navigates_and_runs_commands() {
    let mut app = app_on_fixed_day().await;
    app.clear_event_selection();
    app.handle_key(key(':'));
    assert_eq!(app.mode(), Mode::Palette);

    app.handle_key(key('q'));
    assert_eq!(app.query_list().unwrap().query, "q");
    app.handle_key(KeyEvent::new(KeyCode::Char('w'), KeyModifiers::CONTROL));
    assert_eq!(app.query_list().unwrap().query, "q");
    app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    assert_eq!(app.query_list().unwrap().query, "");

    let press = |code, modifiers| KeyEvent::new(code, modifiers);
    for (pressed, selected) in [
        (press(KeyCode::Down, KeyModifiers::NONE), 1),
        (press(KeyCode::Tab, KeyModifiers::NONE), 2),
        (press(KeyCode::Up, KeyModifiers::NONE), 1),
        (press(KeyCode::BackTab, KeyModifiers::SHIFT), 0),
        (press(KeyCode::BackTab, KeyModifiers::SHIFT), 0),
    ] {
        app.handle_key(pressed);
        assert_eq!(app.query_list().unwrap().selected, selected, "{pressed:?}");
    }

    // Without a selection, Edit Event is unavailable and shows its reason.
    let edit = palette_row(&app, PaletteCommand::EditEvent);
    let entry = app.palette_entries()[edit];
    assert!(!entry.enabled);
    app.query_list_mut().unwrap().selected = edit;
    assert!(
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some(entry.unavailable_reason())
    );
    assert_eq!(app.mode(), Mode::Palette);

    // A query without a match leaves Enter without an entry.
    app.clear_status();
    app.query_list_mut().unwrap().query = "zzz".into();
    assert!(app.palette_entries().is_empty());
    assert!(
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(app.mode(), Mode::Palette);
    assert!(app.status().is_none());
    app.query_list_mut().unwrap().query.clear();

    app.query_list_mut().unwrap().selected = palette_row(&app, PaletteCommand::Refresh);
    assert!(matches!(
        app.handle_key(press(KeyCode::Enter, KeyModifiers::NONE)),
        Some(AppCommand::Worker(WorkerCommand::Refresh))
    ));
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn palette_date_jump_clears_the_palette_query() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key(':'));
    app.query_list_mut().unwrap().query = "go to".into();
    app.execute_action(UserAction::OpenDateJump);
    assert!(matches!(
        app.modal_stack.as_slice(),
        [Modal::Palette(palette), Modal::DateJump(input)]
            if palette.query.is_empty() && input.is_empty()
    ));
}

#[tokio::test]
async fn date_jump_modal_accepts_and_rejects_dates() {
    let mut app = app_on_fixed_day().await;
    let press = |code| KeyEvent::new(code, KeyModifiers::NONE);

    app.execute_action(UserAction::OpenDateJump);
    assert_eq!(app.mode(), Mode::DateJump);
    app.handle_key(press(KeyCode::Esc));
    assert_eq!(app.mode(), Mode::Normal);

    app.execute_action(UserAction::OpenDateJump);
    app.handle_key(key('x'));
    app.handle_key(KeyEvent::new(KeyCode::Char('y'), KeyModifiers::CONTROL));
    assert_eq!(app.input_line(), Some("x"));
    assert!(app.handle_key(press(KeyCode::Enter)).is_none());
    assert_eq!(app.mode(), Mode::DateJump);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Use YYYY-MM-DD, DD.MM.YYYY, today, tomorrow, or yesterday")
    );

    app.handle_key(press(KeyCode::Backspace));
    assert_eq!(app.input_line(), Some(""));

    for character in "tomorrow".chars() {
        app.handle_key(key(character));
    }
    assert!(matches!(
        app.handle_key(press(KeyCode::Enter)),
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(2026, 9, 11).unwrap()
    );
    assert_eq!(app.mode(), Mode::Normal);
}

#[tokio::test]
async fn event_actions_report_when_no_event_is_selected() {
    let mut app = app_on_fixed_day().await;
    app.clear_event_selection();

    for character in ['e', 'd', 'D'] {
        app.clear_status();
        assert!(app.handle_key(key(character)).is_none());
        assert_eq!(app.mode(), Mode::Normal);
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("Select an event first"),
            "{character}"
        );
    }

    assert!(
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .is_none()
    );
    assert_eq!(app.mode(), Mode::Normal, "Enter needs a selected event");
}

#[tokio::test]
async fn details_event_action_reports_when_event_is_gone() {
    let mut app = details_with_link("", "").await;
    assert_eq!(app.mode(), Mode::Details);

    app.snapshot.events.clear();
    assert!(app.handle_key(key('e')).is_none());
    assert_eq!(app.mode(), Mode::Details);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Event no longer exists")
    );
}

#[tokio::test]
async fn goto_date_action_updates_state_and_shows_notice() {
    let mut app = app_on_fixed_day().await;
    app.handle_key(key(':'));
    let target = NaiveDate::from_ymd_opt(2026, 10, 10).unwrap();
    let command = app.execute_action(UserAction::GoToDate(target));

    assert!(matches!(
        command,
        Some(AppCommand::Worker(WorkerCommand::EnsureRange(_)))
    ));
    assert_eq!(app.active_date, target);
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(
        app.status().map(|status| status.text.as_str()),
        Some("Loading October 2026…")
    );
}

#[tokio::test]
async fn toggle_sidebar_action_shows_and_hides_sidebar() {
    let mut app = app_on_fixed_day().await;
    app.execute_action(UserAction::ToggleSidebar);
    assert!(app.sidebar_visible);
    assert_eq!(app.mode(), Mode::Calendars);

    app.execute_action(UserAction::ToggleSidebar);
    assert!(!app.sidebar_visible);
    assert_eq!(app.mode(), Mode::Normal);
}

#[test]
fn encode_url_component_percent_encodes_special_characters() {
    assert_eq!(encode_url_component("Az09-_.~"), "Az09-_.~");
    assert_eq!(encode_url_component("New York"), "New%20York");
    assert_eq!(encode_url_component("a/b?c&d"), "a%2Fb%3Fc%26d");
    assert_eq!(encode_url_component("über"), "%C3%BCber");
}
