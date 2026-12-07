use super::*;

/// Gives the Calendar Manager with the focus in the details pane of `id`.
async fn app_in_details_of(id: &str) -> App {
    let mut app = app_in_calendar_manager().await;
    app.selected_calendar = app.calendar_index(id).unwrap();
    press(&mut app, KeyCode::Tab);
    assert_eq!(modes(&app), [Mode::CalendarDetails]);
    app
}

/// Presses a key with Ctrl.
fn control(app: &mut App, character: char) -> Option<AppCommand> {
    app.handle_key(KeyEvent::new(
        KeyCode::Char(character),
        KeyModifiers::CONTROL,
    ))
}

/// Gives the details form.
fn form(app: &App) -> &CalendarDetailsForm {
    app.calendar_details().unwrap()
}

/// Gives the calendar `id` with a new title and color, as the provider confirms them.
fn confirmed(app: &App, id: &str, title: &str, color: &str) -> CalendarInfo {
    let mut calendar = app.snapshot.calendars[app.calendar_index(id).unwrap()].clone();
    title.clone_into(&mut calendar.title);
    color.clone_into(&mut calendar.color);
    calendar
}

#[tokio::test]
async fn ctrl_c_asks_to_discard_an_unsaved_details_form_and_quits_a_clean_one() {
    let mut app = app_in_details_of("work").await;
    control(&mut app, 'c');
    assert!(app.should_quit, "a clean form quits");

    let mut app = app_in_details_of("work").await;
    type_text(&mut app, "x");
    assert!(form(&app).has_changes());
    control(&mut app, 'c');
    assert!(!app.should_quit);
    assert_eq!(app.mode(), Mode::DiscardConfirm);

    // The Help above an unsaved form closes on Ctrl-C and keeps the form.
    let mut app = app_in_details_of("work").await;
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Right);
    assert!(form(&app).has_changes());
    press(&mut app, KeyCode::Char('?'));
    assert_eq!(app.mode(), Mode::Help);
    control(&mut app, 'c');
    assert!(!app.should_quit);
    assert_eq!(app.mode(), Mode::CalendarDetails);
    assert!(form(&app).has_changes());
}

#[tokio::test]
async fn the_name_row_edits_the_name_in_place_and_ctrl_s_renames_the_calendar() {
    let mut app = app_in_details_of("work").await;
    assert_eq!(form(&app).row, CalendarDetailsRow::Name);
    control(&mut app, 'u');
    // `j`, `k`, `h`, `l` and `q` are text in the Name row.
    type_text(&mut app, "jkhlq Job");
    assert_eq!(form(&app).name.text(), "jkhlq Job");
    assert_eq!(modes(&app), [Mode::CalendarDetails]);
    control(&mut app, 'u');
    type_text(&mut app, "Job");

    let command = save(&mut app);
    assert_eq!(
        command_text(command.as_ref()),
        worker_command_text(WorkerCommand::RenameCalendar(RenameCalendarRequest {
            calendar_id: "work".into(),
            title: "Job".into(),
        }))
    );
    assert_eq!(app.mutation_state, MutationState::Saving);
    assert!(
        save(&mut app).is_none(),
        "a second Ctrl-S waits for the save"
    );

    let renamed = confirmed(&app, "work", "Job", "#4C8DFF");
    app.apply_update(WorkerUpdate::CalendarRenameSucceeded(renamed));
    assert_eq!(modes(&app), [Mode::CalendarDetails]);
    assert_eq!(app.mutation_state, MutationState::Idle);
    assert!(!form(&app).has_changes());
    assert_eq!(
        status(&app),
        Some(("Calendar renamed", crate::app::StatusKind::Notice))
    );
}

#[tokio::test]
async fn an_empty_name_is_not_saved() {
    let mut app = app_in_details_of("work").await;
    control(&mut app, 'u');
    type_text(&mut app, "   ");
    assert!(save(&mut app).is_none());
    assert_eq!(
        status(&app),
        Some(("Calendar title is required", crate::app::StatusKind::Error))
    );
    assert_eq!(app.mutation_state, MutationState::Idle);
}

#[tokio::test]
async fn a_save_without_a_change_sends_nothing() {
    let mut app = app_in_details_of("work").await;
    assert!(save(&mut app).is_none());
    assert_eq!(
        status(&app),
        Some(("No changes to save", crate::app::StatusKind::Notice))
    );
}

#[tokio::test]
async fn the_color_row_cycles_the_theme_colors_and_ctrl_s_sets_the_color() {
    let mut app = app_in_details_of("work").await;
    press(&mut app, KeyCode::Down);
    assert_eq!(form(&app).row, CalendarDetailsRow::Color);
    // The color of the calendar is no choice, so it comes first and the cycle returns to it.
    assert_eq!(form(&app).color, "#4C8DFF");
    assert_eq!(form(&app).color_label(), "#4C8DFF");
    press(&mut app, KeyCode::Right);
    assert_eq!(form(&app).color_label(), "Red  #CC2222");
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(form(&app).color, "#FF6666");
    press(&mut app, KeyCode::Left);
    press(&mut app, KeyCode::Left);
    assert_eq!(form(&app).color, "#4C8DFF");
    press(&mut app, KeyCode::Left);
    assert_eq!(form(&app).color, "#FF66FF", "the cycle wraps at the start");
    assert_eq!(modes(&app), [Mode::CalendarDetails]);

    let command = save(&mut app);
    assert_eq!(
        command_text(command.as_ref()),
        worker_command_text(WorkerCommand::SetCalendarColor(SetCalendarColorRequest {
            calendar_id: "work".into(),
            color: "#FF66FF".into(),
        }))
    );
    let colored = confirmed(&app, "work", "Work", "#FF66FF");
    app.apply_update(WorkerUpdate::CalendarColorSucceeded(colored));
    assert_eq!(app.mutation_state, MutationState::Idle);
    assert!(!form(&app).has_changes());
    assert_eq!(
        status(&app),
        Some(("Calendar color updated", crate::app::StatusKind::Notice))
    );
}

#[tokio::test]
async fn the_color_row_takes_j_and_k_as_row_keys_and_question_mark_as_help() {
    let mut app = app_in_details_of("work").await;
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(form(&app).name.text(), "Workj", "j is text in the Name row");
    control(&mut app, 'h');
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('j'));
    assert_eq!(form(&app).row, CalendarDetailsRow::Color);
    press(&mut app, KeyCode::Char('k'));
    assert_eq!(form(&app).row, CalendarDetailsRow::Name);
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char('?'));
    assert_eq!(modes(&app), [Mode::CalendarDetails, Mode::Help]);
    press(&mut app, KeyCode::Esc);
    assert_eq!(modes(&app), [Mode::CalendarDetails]);
    press(&mut app, KeyCode::Up);
    assert_eq!(form(&app).row, CalendarDetailsRow::Name);
}

#[tokio::test]
async fn a_changed_name_and_color_send_two_commands_and_the_save_ends_after_both() {
    let mut app = app_in_details_of("work").await;
    type_text(&mut app, " 2");
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Right);

    let command = save(&mut app);
    assert_eq!(
        command_text(command.as_ref()),
        worker_command_text(WorkerCommand::Sequence(vec![
            WorkerCommand::RenameCalendar(RenameCalendarRequest {
                calendar_id: "work".into(),
                title: "Work 2".into(),
            }),
            WorkerCommand::SetCalendarColor(SetCalendarColorRequest {
                calendar_id: "work".into(),
                color: "#CC2222".into(),
            }),
        ]))
    );

    let renamed = confirmed(&app, "work", "Work 2", "#4C8DFF");
    app.apply_update(WorkerUpdate::CalendarRenameSucceeded(renamed));
    assert_eq!(app.mutation_state, MutationState::Saving);
    assert!(form(&app).color_changed());
    let colored = confirmed(&app, "work", "Work 2", "#CC2222");
    app.apply_update(WorkerUpdate::CalendarColorSucceeded(colored));
    assert_eq!(app.mutation_state, MutationState::Idle);
    assert!(!form(&app).has_changes());
    assert_eq!(modes(&app), [Mode::CalendarDetails]);
}

#[tokio::test]
async fn a_failed_rename_keeps_the_changed_name_for_a_retry() {
    let mut app = app_in_details_of("work").await;
    type_text(&mut app, " 2");
    assert!(save(&mut app).is_some());
    app.apply_update(WorkerUpdate::CalendarRenameFailed(
        CalendarError::PermissionDenied,
    ));
    assert_eq!(modes(&app), [Mode::CalendarDetails]);
    assert_eq!(app.mutation_state, MutationState::Failed);
    assert_eq!(form(&app).name.text(), "Work 2");
    assert!(save(&mut app).is_some(), "the retry sends the rename again");
}

#[tokio::test]
async fn a_color_success_after_a_failed_rename_keeps_the_rename_error() {
    let mut app = app_in_details_of("work").await;
    type_text(&mut app, " 2");
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Right);
    assert!(save(&mut app).is_some());
    app.apply_update(WorkerUpdate::CalendarRenameFailed(
        CalendarError::PermissionDenied,
    ));
    let error = status(&app).map(|(text, kind)| (text.to_owned(), kind));
    let colored = confirmed(&app, "work", "Work", "#CC2222");
    app.apply_update(WorkerUpdate::CalendarColorSucceeded(colored));
    assert_eq!(
        status(&app).map(|(text, kind)| (text.to_owned(), kind)),
        error
    );
    assert_eq!(form(&app).name.text(), "Work 2");
}

#[tokio::test]
async fn a_read_only_calendar_keeps_its_rows_and_the_status_line_says_why() {
    let mut app = app_in_details_of("shared").await;
    press(&mut app, KeyCode::Left);
    assert_eq!(status(&app), None, "a cursor move changes nothing");
    press(&mut app, KeyCode::Char('x'));
    assert_eq!(form(&app).name.text(), "Shared Calendar");
    assert_eq!(
        status(&app),
        Some((
            "This calendar's metadata cannot be modified",
            crate::app::StatusKind::Error
        ))
    );
    control(&mut app, 'g');
    assert!(app.take_editor_request().is_none());

    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Right);
    assert!(!form(&app).color_changed());
    assert_eq!(
        status(&app),
        Some((
            "Calendar metadata is read-only",
            crate::app::StatusKind::Error
        ))
    );
    assert!(save(&mut app).is_none());
    assert_eq!(modes(&app), [Mode::CalendarDetails]);
}

#[tokio::test]
async fn a_backend_without_the_change_keeps_the_rows_and_names_the_limit() {
    let mut app = app_in_details_of("work").await;
    app.calendar_capabilities.can_update = false;
    app.calendar_capabilities.can_change_color = false;
    press(&mut app, KeyCode::Char('x'));
    assert_eq!(form(&app).name.text(), "Work");
    assert_eq!(
        status(&app),
        Some((
            "Calendar renaming is not supported",
            crate::app::StatusKind::Error
        ))
    );
    press(&mut app, KeyCode::Down);
    press(&mut app, KeyCode::Char(' '));
    assert_eq!(
        status(&app),
        Some((
            "Calendar color changes are not supported",
            crate::app::StatusKind::Error
        ))
    );
}

#[tokio::test]
async fn esc_without_a_change_returns_to_the_list() {
    let mut app = app_in_details_of("work").await;
    // A typed space after the name is no change, because the save trims the name.
    type_text(&mut app, " ");
    press(&mut app, KeyCode::Esc);
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert!(app.calendar_details().is_none());
}

#[tokio::test]
async fn esc_with_a_change_asks_and_n_drops_the_change() {
    let mut app = app_in_details_of("work").await;
    type_text(&mut app, " 2");
    press(&mut app, KeyCode::Esc);
    assert_eq!(modes(&app), [Mode::CalendarDetails, Mode::DiscardConfirm]);
    // Esc in the question continues the edit.
    press(&mut app, KeyCode::Esc);
    assert_eq!(modes(&app), [Mode::CalendarDetails]);
    assert_eq!(form(&app).name.text(), "Work 2");

    press(&mut app, KeyCode::Tab);
    assert_eq!(modes(&app), [Mode::CalendarDetails, Mode::DiscardConfirm]);
    assert!(press(&mut app, KeyCode::Char('n')).is_none());
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert_eq!(app.snapshot.calendars[0].title, "Work");
}

#[tokio::test]
async fn esc_with_a_change_and_y_saves_and_returns_to_the_list_after_the_save() {
    let mut app = app_in_details_of("work").await;
    type_text(&mut app, " 2");
    press(&mut app, KeyCode::Esc);
    let command = press(&mut app, KeyCode::Char('y'));
    assert_eq!(
        command_text(command.as_ref()),
        worker_command_text(WorkerCommand::RenameCalendar(RenameCalendarRequest {
            calendar_id: "work".into(),
            title: "Work 2".into(),
        }))
    );
    assert_eq!(modes(&app), [Mode::CalendarDetails]);

    let renamed = confirmed(&app, "work", "Work 2", "#4C8DFF");
    app.apply_update(WorkerUpdate::CalendarRenameSucceeded(renamed));
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert_eq!(app.mutation_state, MutationState::Idle);
}

#[tokio::test]
async fn a_late_rename_reply_keeps_the_list_and_selects_the_renamed_calendar() {
    let mut app = app_in_details_of("work").await;
    type_text(&mut app, " 2");
    assert!(save(&mut app).is_some());
    // The user leaves the pane before the reply. The drop of the change is the user's choice.
    press(&mut app, KeyCode::Esc);
    press(&mut app, KeyCode::Char('n'));
    press(&mut app, KeyCode::Char('j'));

    let renamed = confirmed(&app, "work", "Work 2", "#4C8DFF");
    app.apply_update(WorkerUpdate::CalendarRenameSucceeded(renamed.clone()));
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    let mut calendars = app.snapshot.calendars.clone();
    calendars[0] = renamed;
    calendars.reverse();
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars,
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Timestamp::now()),
    }));
    assert_eq!(app.snapshot.calendars[app.selected_calendar].id, "work");
    assert_eq!(
        app.snapshot.calendars[app.selected_calendar].title,
        "Work 2"
    );
}

#[tokio::test]
async fn a_click_moves_the_focus_and_a_second_click_toggles_the_calendar() {
    let mut app = app_in_calendar_manager().await;
    assert!(!app.click_calendar(1), "the first click only selects");
    assert_eq!(app.selected_calendar, 1);
    assert!(app.click_calendar(1), "a second click toggles");

    press(&mut app, KeyCode::Tab);
    type_text(&mut app, " 2");
    assert!(!app.click_calendar(3));
    assert_eq!(modes(&app), [Mode::CalendarDetails, Mode::DiscardConfirm]);
    assert_eq!(app.selected_calendar, 1, "the question keeps the selection");
    press(&mut app, KeyCode::Char('n'));

    press(&mut app, KeyCode::Tab);
    assert!(!app.click_calendar(3));
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert_eq!(app.selected_calendar, 3);
}

#[test]
fn a_color_with_signed_hex_digits_is_no_color() {
    for color in ["#+f+f+f", "#-10000", "#+FF00F"] {
        let form = CalendarTextForm {
            calendar_id: "work".into(),
            attribute: CalendarAttribute::Color,
            value: color.into(),
        };
        assert_eq!(
            form.to_command().unwrap_err(),
            "Calendar color must use #RRGGBB",
            "{color:?}"
        );
        assert!(parse_hex_color(color).is_none(), "{color:?}");
    }
    assert!(parse_hex_color("#336699").is_some());
}

#[test]
fn every_color_choice_is_a_valid_uppercase_color() {
    for (name, hex) in CALENDAR_COLOR_CHOICES {
        assert!(parse_hex_color(hex).is_some(), "{name}");
        assert_eq!(hex, hex.to_ascii_uppercase(), "{name}");
    }
}

#[tokio::test]
async fn the_capital_n_and_y_answer_the_details_question_like_the_small_letters() {
    let mut app = app_in_details_of("work").await;
    type_text(&mut app, " 2");
    press(&mut app, KeyCode::Esc);
    assert!(press(&mut app, KeyCode::Char('N')).is_none());
    assert_eq!(modes(&app), [Mode::CalendarManager]);
    assert_eq!(app.snapshot.calendars[0].title, "Work");

    let mut app = app_in_details_of("work").await;
    type_text(&mut app, " 2");
    press(&mut app, KeyCode::Esc);
    let command = press(&mut app, KeyCode::Char('Y'));
    assert_eq!(
        command_text(command.as_ref()),
        worker_command_text(WorkerCommand::RenameCalendar(RenameCalendarRequest {
            calendar_id: "work".into(),
            title: "Work 2".into(),
        }))
    );
}

#[tokio::test]
async fn a_saved_name_with_outer_spaces_is_no_change() {
    let app = app_in_calendar_manager().await;
    let mut calendar = app.snapshot.calendars[0].clone();
    "Family ".clone_into(&mut calendar.title);
    let form = CalendarDetailsForm::new(&calendar);
    assert!(!form.name_changed());
}
