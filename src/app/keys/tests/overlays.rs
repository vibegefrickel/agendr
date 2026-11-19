use super::*;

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
        status_text(&app),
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
    assert_eq!(app.query_list().unwrap().query.text(), "fixture");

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
    assert_eq!(app.query_list().unwrap().query.text(), "fixtur");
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
    assert_eq!(app.query_list().unwrap().query.text(), "q");
    app.handle_key(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::CONTROL));
    assert_eq!(app.query_list().unwrap().query.text(), "q");
    app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
    assert_eq!(app.query_list().unwrap().query.text(), "");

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
    assert_eq!(status_text(&app), Some(entry.unavailable_reason()));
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
    app.query_list_mut().unwrap().query = crate::text_field::TextField::default();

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
            if palette.query.text().is_empty() && input.text().is_empty()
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
        status_text(&app),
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

#[test]
fn encode_url_component_percent_encodes_special_characters() {
    assert_eq!(encode_url_component("Az09-_.~"), "Az09-_.~");
    assert_eq!(encode_url_component("New York"), "New%20York");
    assert_eq!(encode_url_component("a/b?c&d"), "a%2Fb%3Fc%26d");
    assert_eq!(encode_url_component("über"), "%C3%BCber");
}

#[tokio::test]
async fn an_overlay_handler_without_its_overlay_changes_nothing() {
    let mut app = app_on_fixed_day().await;
    let status_before = status_text(&app).map(str::to_owned);
    let enter = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
    assert!(app.handle_search(enter).is_none());
    assert!(app.handle_palette(enter).is_none());
    assert!(app.handle_date_jump(enter).is_none());
    assert_eq!(app.mode(), Mode::Normal);
    assert_eq!(app.active_date, FIXED_DAY);
    assert_eq!(status_text(&app), status_before.as_deref());
}
