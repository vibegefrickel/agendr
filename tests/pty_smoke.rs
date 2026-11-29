//! End-to-end tests of the terminal. `script` allocates a real pseudo-terminal, so that the raw
//! mode and the event stream of Crossterm run without a mock.
//!
//! The tests do not wait for fixed delays. `script -F` writes the transcript after each output,
//! and the tests replay it on a virtual screen. Each step writes keys and then waits until the
//! screen shows the result. Thus no key arrives before raw mode, and no Esc arrives in one read
//! with the next key, where crossterm reads the two as Alt-key.

#![expect(
    clippy::tests_outside_test_module,
    reason = "an integration test crate holds its tests at the crate root by design"
)]

mod common;

use common::pty::{
    FIRST_FRAME_TITLE, Session, complete_frames, mouse_report, poll_until, render_screen,
};
use jiff::{ToSpan as _, ZonedDateTime, tz::TimeZone};
use std::path::{Path, PathBuf};
use tempfile::tempdir;

#[test]
fn the_virtual_screen_places_text_at_the_cursor_and_keeps_old_cells() {
    let output = "\u{1b}[2J\u{1b}[1;1HAlpha\u{1b}[38;5;1m Beta\u{1b}[2;3H🔒x\u{1b}[1;3HZ";
    let screen = render_screen(output);
    let mut lines = screen.lines();
    assert_eq!(lines.next(), Some("AlZha Beta"));
    assert_eq!(lines.next(), Some("  🔒x"));
}

#[test]
fn the_virtual_screen_ignores_window_titles_and_short_escapes() {
    let output = "\u{1b}]0;Title one\u{7}A\u{1b}]2;Title two\u{1b}\\B\u{1b}7C";
    assert_eq!(render_screen(output).lines().next(), Some("ABC"));
}

#[test]
fn the_virtual_screen_shows_only_the_complete_frames() {
    let output = b"\x1b[?2026hOld\x1b[?2026l\x1b[?2026h\x1b[1;1HNe";
    assert_eq!(complete_frames(output), b"\x1b[?2026hOld\x1b[?2026l");
    assert!(complete_frames(b"\x1b[?2026hHalf").is_empty());
}

#[cfg(unix)]
fn crash_once_helper(directory: &Path) -> std::io::Result<PathBuf> {
    use std::os::unix::fs::PermissionsExt;

    let helper = directory.join("ipc-helper.py");
    let state = directory.join("crashed-once");
    std::fs::write(
        &helper,
        format!(
            r#"#!/usr/bin/env python3
import json, os, sys
state = {state:?}
try:
    starts = int(open(state).read())
except (FileNotFoundError, ValueError):
    starts = 0
open(state, "w").write(str(starts + 1))
crash = starts == 0
for line in sys.stdin:
    request = json.loads(line)
    if crash:
        sys.exit(0)
    method = request["method"]
    result = "fullAccess" if method == "authorizationStatus" else []
    print(json.dumps({{"protocol": 4, "id": request["id"], "result": result}}), flush=True)
"#,
            state = state.display().to_string(),
        ),
    )?;
    let mut permissions = std::fs::metadata(&helper)?.permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(&helper, permissions)?;
    Ok(helper)
}

#[tokio::test]
async fn tui_starts_navigates_and_quits_in_a_pseudo_terminal() {
    let before_start = ZonedDateTime::now().date();
    let mut session = Session::start_mock().await;
    let after_start = ZonedDateTime::now().date();
    // The keys go through the PTY and not through App methods. They cover the real crossterm
    // event loop.
    // From the 7-day start, two steps reach Days(11), then the Fortnight and the Month.
    // The right edge of the status bar names the zoom level. The Month title names the month of
    // the selected day.
    session.press(b"----", " MONTH  ").await;
    // Midnight at a month end can split the two reads. Then the title is not certain, so the
    // test waits for the grid only.
    let next_month = |date: jiff::civil::Date| {
        let next = date.checked_add(1.month()).unwrap();
        next.strftime("%B %Y").to_string().to_uppercase()
    };
    let title = if before_start.month() == after_start.month() {
        next_month(before_start)
    } else {
        "Mo Tu We Th Fr Sa Su".to_owned()
    };
    session.press(b"L", &title).await;
    // The next steps reach the Year and the Years, and the zoom stops there.
    session.press(b"-", "Mo Tu We Th Fr Sa Su").await;
    session.press(b"--", " YEARS  ").await;
    // `+` steps back to the Year, and `=` zooms in like `+` to the Month.
    session.press(b"+", "Mo Tu We Th Fr Sa Su").await;
    session.press(b"=", " MONTH  ").await;
    session.press(b"m", "─ Calendars ").await;
    session.press(b"j", "calendar-delete-test").await;
    session.press_until_gone(b"\x1b", "─ Calendars ").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_writes_diagnostics_to_the_log_file_and_not_to_the_screen_in_a_pseudo_terminal() {
    let mut session = Session::start_with_log_filter(
        tempdir().unwrap(),
        "backend = \"mock\"\n",
        &["--mock"],
        Some("trace"),
    );
    session.wait_for(FIRST_FRAME_TITLE).await;
    // The Agenda level sends the agenda events, and the startup sync sends the pipeline events.
    // The dot before the title shows only in the agenda rows, not in the time grid.
    session.press(b"++++++", "● Team stand-up").await;
    let status = session.quit(b"q").await;
    assert!(status.success());

    let log = std::fs::read_to_string(session.data.join("agendr.log")).unwrap();
    for line in ["agenda render", "agenda event row", "pipeline gap"] {
        assert!(log.contains(line), "{line} is not in the log:\n{log}");
    }
    // The transcript holds each byte that agendr wrote to the terminal, stdout and stderr.
    let transcript =
        String::from_utf8_lossy(&std::fs::read(&session.transcript).unwrap()).into_owned();
    for line in ["agenda render", "pipeline", "TRACE", "DEBUG"] {
        assert!(!transcript.contains(line), "{line} is on the terminal");
    }
}

#[tokio::test]
async fn tui_starts_and_shows_a_log_file_problem_in_a_pseudo_terminal() {
    let directory = tempdir().unwrap();
    // A directory in the place of the log file makes the open fail.
    std::fs::create_dir_all(directory.path().join("data").join("agendr.log")).unwrap();
    let mut session = Session::start(directory, "backend = \"mock\"\n", &["--mock"]);
    session.wait_for("agendr cannot write the log file").await;
    session.wait_for(FIRST_FRAME_TITLE).await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_searches_cached_events_opens_the_editor_and_returns_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    // The first Enter jumps to the cached result in the agenda. The second Enter edits the
    // recurring stand-up, so the scope question comes first.
    session.press(b"/Team\r", "● Team stand-up").await;
    session.press(b"\r", "edit recurring event").await;
    session
        .press_until_gone(b"\x1b", "edit recurring event")
        .await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_opens_filters_executes_and_cancels_the_command_palette_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    // Filter the palette to Go to date and run it. Cancel the date prompt back to the palette.
    // Cancel the palette and quit.
    session.press(b":Go to date\r", "Go to date:").await;
    session.press(b"\x1b", "New event  [n]").await;
    session.press_until_gone(b"\x1b", "New event  [n]").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_opens_and_cancels_the_insert_line_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    // The insert line lies in the omnibox under the bar, after its prompt `+`.
    session.press(b"i", " INSERT ").await;
    session.press(b"Lunch", "+Lunch").await;
    session.press_until_gone(b"\x1b", "+Lunch").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_opens_and_cancels_the_editor_with_enter_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    // Skip the recurring stand-up in the agenda. Enter opens the editor of a normal event. Esc
    // cancels it, and the agenda shows the event again.
    session.press(b"++++++", "● Team stand-up").await;
    session.press(b"j", "▶  13:00").await;
    let editor = session.press(b"\r", "Edit Event").await;
    assert!(editor.contains("Architecture review"), "{editor}");
    let agenda = session.press_until_gone(b"\x1b", "Edit Event").await;
    assert!(agenda.contains("▶  13:00"), "{agenda}");
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_adds_a_structured_relative_alarm_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    // The Alerts field follows the URL field. Open its manager and the presets. Choose 10 minutes
    // before, then discard the draft.
    session.press(b"n", "Create Event").await;
    session
        .press(b"\t\t\t\t\t\t\t\ta", "Add: At event time")
        .await;
    session.press(b"jj", "Add: 10 minutes before").await;
    session.press(b"\r", "> 10m before").await;
    session.press(b"\x1b", "unsaved changes").await;
    session.press_until_gone(b"n", "unsaved changes").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_creates_a_calendar_in_the_manager_through_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    session.press(b"m", "─ Calendars ").await;
    session.press(b"c", "Create Calendar").await;
    session
        .press(b"Calendar Created", "Title:      Calendar Created")
        .await;
    // Tab moves to Source with no visible change. Right selects the first source.
    session
        .press(b"\t\t\x1b[C", "Source:     Google Workspace")
        .await;
    // The worker saves the cache before it sends the new calendar list. Thus the list entry
    // proves the save. The footer status is no signal: a backend state can hide it.
    let manager = session.press(b"\x13", "[x] ● Calendar Created").await;
    assert!(!manager.contains("Create Calendar"), "{manager}");
    // Return through the manager before the quit, so that no `q` lands in a form field.
    session.press_until_gone(b"\x1b", "─ Calendars ").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
    assert!(
        session
            .cached_snapshot()
            .calendars
            .iter()
            .any(|calendar| calendar.title == "Calendar Created")
    );
}

#[tokio::test]
async fn tui_renames_a_calendar_in_the_manager_through_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    session.press(b"m", "─ Calendars ").await;
    // Tab moves the focus to the details pane. Ctrl-U clears the Name field.
    session.press(b"\t\x15Work Renamed", "Work Renamed").await;
    // The list entry comes with the calendar list that the worker sends after the save.
    session.press(b"\x13", "[x] ● Work Renamed").await;
    // The save leaves no change, so Tab returns to the list without a question, and `q`
    // closes the manager.
    session.press_until_gone(b"\tq", "─ Calendars ").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
    assert!(
        session
            .cached_snapshot()
            .calendars
            .iter()
            .any(|calendar| calendar.id == "work" && calendar.title == "Work Renamed")
    );
}

#[tokio::test]
async fn tui_changes_a_calendar_color_in_the_manager_through_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    session.press(b"m", "─ Calendars ").await;
    // Tab moves the focus to the details pane, and Down selects the Color row. Right takes
    // the first theme color after the color of Work.
    session.press(b"\t\x1b[B\x1b[C", "Red  #CC2222").await;
    // The new color shows no other text, so the cache is the signal.
    session.send(b"\x13").await;
    session
        .wait_for_cache("the color #CC2222 of Work in the cache", |snapshot| {
            snapshot
                .calendars
                .iter()
                .any(|calendar| calendar.id == "work" && calendar.color == "#CC2222")
        })
        .await;
    // The worker sends the success before it saves the cache, and the event loop applies a
    // waiting update before a key. Thus the save leaves no change when Tab arrives. Tab returns
    // to the list without a question, and `q` closes the manager.
    session.press_until_gone(b"\tq", "─ Calendars ").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_deletes_a_calendar_only_after_explicit_confirmation_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    // Open the Calendar Manager. The cache orders the mock metadata by account and title, so the
    // delete fixture follows Work.
    session.press(b"m", "─ Calendars ").await;
    session.press(b"j", "calendar-delete-test").await;
    session.press(b"d", "delete calendar").await;
    // The test cancels the first confirmation. The second `d` and `y` show that the delete
    // request follows only an explicit consent.
    session.press_until_gone(b"n", "delete calendar").await;
    session.press(b"d", "delete calendar").await;
    // The list entry goes with the calendar list that the worker sends after the save.
    session.press_until_gone(b"y", "[x] ● Delete Test").await;
    session.press_until_gone(b"\x1b", "─ Calendars ").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
    assert!(
        session
            .cached_snapshot()
            .calendars
            .iter()
            .all(|calendar| calendar.id != "calendar-delete-test")
    );
}

#[tokio::test]
async fn tui_inserts_an_event_through_a_pseudo_terminal() {
    // Midnight can split the two reads, so the event can be on either day.
    let day_before_start = ZonedDateTime::now().date();
    let mut session = Session::start_mock().await;
    let day_after_start = ZonedDateTime::now().date();
    let expected_starts = [
        day_before_start.at(14, 0, 0, 0),
        day_after_start.at(14, 0, 0, 0),
    ];
    session.press(b"a", " INSERT ").await;
    session
        .press(
            b"14:00 PTY insert @ Room in Kalender work / note",
            "+14:00 PTY insert @ Room in Kalender work / note",
        )
        .await;
    session.press_until_gone(b"\x13", "+14:00 PTY insert").await;
    session
        .wait_for_cache("the inserted event in the cache", |snapshot| {
            snapshot.events.iter().any(|event| {
                let local_start = event.start.to_zoned_datetime(TimeZone::system()).datetime();
                event.title == "PTY insert"
                    && event.location == "Room"
                    && event.notes == "note"
                    && event.calendar_id == "work"
                    && !event.all_day
                    && expected_starts.contains(&local_start)
            })
        })
        .await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_cycles_recurrence_ends_and_renders_the_end_date_row_in_a_pseudo_terminal() {
    // A new event starts today, and agendr drops an end date before the start.
    let end_date = ZonedDateTime::now()
        .date()
        .checked_add(12.months())
        .unwrap();
    let mut session = Session::start_mock().await;
    // A new event has no recurrence. Tab to Repeat and choose Daily. Pass Interval to Ends,
    // select On date and enter a date in the buffer.
    session.press(b"n", "Create Event").await;
    session
        .press(b"\t\t\t\t\t\t\t\t\t\x1b[C\t\t\x1b[C", "End date:")
        .await;
    session
        .press(
            format!("\t{}", end_date.strftime("%Y-%m-%d")).as_bytes(),
            &format!("Repeats every day Until {}", end_date.strftime("%-d %b %Y")),
        )
        .await;
    // Return to Ends. Select After occurrences and enter a valid count.
    let form = session
        .press(b"\x1b[Z\x1b[C\t10", "Repeats every day For 10 occurrences")
        .await;
    assert!(form.contains("Occurrences:"), "{form}");
    // The mode switch leaves a changed draft. Discard it before the quit, so that the test shows a
    // normal end of the terminal session.
    session.press(b"\x1b", "unsaved changes").await;
    session.press_until_gone(b"n", "unsaved changes").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_opens_the_recurring_edit_scope_modal_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    // The first event of the deterministic mock is the recurring Team stand-up.
    let modal = session.press(b"e", "edit recurring event").await;
    assert!(modal.contains("this occurrence"), "{modal}");
    assert!(modal.contains("this and future"), "{modal}");
    assert!(!modal.contains("Entire series"), "{modal}");
    session.press(b"1", "Edit Event").await;
    // The opened editor has no change, so Esc returns to the calendar before the quit.
    session.press_until_gone(b"\x1b", "Edit Event").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_cancels_the_recurring_delete_scope_modal_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    let modal = session.press(b"d", "delete recurring event").await;
    assert!(modal.contains("this occurrence"), "{modal}");
    assert!(modal.contains("this and future"), "{modal}");
    assert!(!modal.contains("Entire series"), "{modal}");
    session
        .press_until_gone(b"\x1b", "delete recurring event")
        .await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[cfg(unix)]
#[tokio::test]
async fn tui_survives_a_helper_crash_and_reconnects_in_a_pseudo_terminal() {
    let directory = tempdir().unwrap();
    let helper = crash_once_helper(directory.path()).unwrap();
    let starts = directory.path().join("crashed-once");
    let config = format!(
        "service_path = {:?}\nrefresh_seconds = 3600\n",
        helper.display().to_string()
    );
    let mut session = Session::start(directory, &config, &[]);
    // The first frame comes after raw mode. Without demo events, the day header row of the
    // default 7-day zoom is the signal. A status replaces the footer, so the footer is no signal.
    session.wait_for("Mon ").await;
    // The first helper process exits during the worker's authorization call.
    // The supervisor starts a second helper after its 1s retry delay.
    poll_until("a second helper start", || {
        let count = std::fs::read_to_string(&starts).unwrap_or_default();
        if count.parse::<u32>().is_ok_and(|count| count >= 2) {
            Ok(())
        } else {
            Err(format!("helper starts: {count:?}"))
        }
    })
    .await;
    // The TUI still takes keys while the worker syncs with the new helper.
    let status = session.quit(b"Lq").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_shows_the_offline_cache_when_the_helper_is_missing_in_a_pseudo_terminal() {
    // The helper search also looks next to the binary and below the start folder. A copy of the
    // binary in an empty folder finds no helper, so the test never reaches the real calendars.
    let directory = tempdir().unwrap();
    let binary = directory.path().join("agendr");
    std::fs::copy(env!("CARGO_BIN_EXE_agendr"), &binary).unwrap();
    // macOS examines a new executable at its first start. This start takes the delay before
    // the session.
    std::process::Command::new(&binary)
        .arg("--version")
        .output()
        .unwrap();
    let missing = directory.path().join("missing").join("agendr-service");
    let config = format!("service_path = {:?}\n", missing.display().to_string());
    let working_directory = directory.path().to_path_buf();
    let mut session = Session::launch(
        directory,
        &config,
        &[],
        &[],
        &binary,
        Some(&working_directory),
    );
    // The middle of the status bar cuts the long error text, so the test waits for its start.
    session.wait_for("unavailable: agendr-service").await;
    session.wait_for("BACKEND DISCONNECTED").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_drags_an_event_and_a_focus_loss_cancels_the_drag_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    let (column, row) = session.position_of("Architecture");
    session.send(&mouse_report(0, column, row, false)).await;
    session
        .press(&mouse_report(32, column, row + 4, false), "Drag preview")
        .await;
    // A lost focus ends the drag without a drop. The click selected the event, so its marker
    // now takes the place where the title began, and the box stays where it was.
    session.press_until_gone(b"\x1b[O", "Drag preview").await;
    assert_eq!(session.position_of("▶ Architecture"), (column, row));
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_drops_a_dragged_event_on_a_new_time_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    let start_of_review = |snapshot: &agendr::model::Snapshot| {
        snapshot
            .events
            .iter()
            .find(|event| event.id == "mock-review")
            .map(|event| event.start)
    };
    // The cache holds the seeded start time after the first sync.
    session
        .wait_for_cache("the seeded review in the cache", |snapshot| {
            start_of_review(snapshot).is_some()
        })
        .await;
    let before = start_of_review(&session.cached_snapshot()).unwrap();
    let (column, row) = session.position_of("Architecture");
    session.send(&mouse_report(0, column, row, false)).await;
    session
        .press(&mouse_report(32, column, row + 4, false), "Drag preview")
        .await;
    session
        .press_until_gone(&mouse_report(0, column, row + 4, true), "Drag preview")
        .await;
    // The worker saves the cache after the success update, so the cache shows the new start.
    session
        .wait_for_cache("the review on a new start time", |snapshot| {
            start_of_review(snapshot).is_some_and(|start| start != before)
        })
        .await;
    // Four rows of 30 minutes each at this terminal size.
    let after = start_of_review(&session.cached_snapshot()).unwrap();
    assert_eq!(after.duration_since(before).as_mins(), 120);
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_redraws_with_the_new_size_after_a_resize_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    session.press(b"m", "─ Calendars ").await;
    // At 120 columns, the details pane is right of the list. Below 60 columns, it is below.
    // The event loop has no resize arm. The catch-all arm wakes the loop, and `Terminal::draw`
    // calls `autoresize` itself. This test proves that a resize still redraws.
    session.resize_columns(50);
    session
        .wait_until(
            "the details pane below the list on the narrow screen",
            |screen| {
                screen.contains("─ Calendar ")
                    && !screen
                        .lines()
                        .any(|line| line.contains("─ Calendars ") && line.contains("─ Calendar "))
            },
        )
        .await;
    // The first `q` closes the Calendar Manager, the second ends agendr.
    let status = session.quit(b"qq").await;
    assert!(status.success());
}

/// Writes an editor script that replaces the text of the file in `$1` with `text`.
///
/// Before the write, the script sends SIGINT to its process group, as the `Ctrl-C` of a
/// terminal in cooked mode does. The script itself ignores the signal.
fn fake_editor(directory: &Path, text: &str) -> std::io::Result<PathBuf> {
    use std::os::unix::{fs::PermissionsExt, process::CommandExt};

    let editor = directory.join("fake-editor.sh");
    std::fs::write(
        &editor,
        format!("#!/bin/sh\ntrap '' INT\nkill -INT 0\nprintf '%s' {text:?} > \"$1\"\n"),
    )?;
    let mut permissions = std::fs::metadata(&editor)?.permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(&editor, permissions)?;
    // macOS examines a new executable at its first start, and that can take seconds. A first
    // start here keeps that time out of the waits of the session. The start goes into its own
    // process group, so that its SIGINT does not reach the test.
    let probe = directory.join("probe.txt");
    std::process::Command::new(&editor)
        .process_group(0)
        .arg(&probe)
        .status()?;
    Ok(editor)
}

/// Writes an editor script that writes `text` and then waits until the file `go` exists. A
/// test types keys while the editor runs and then lets the editor end.
fn waiting_editor(directory: &Path, text: &str) -> std::io::Result<(PathBuf, PathBuf, PathBuf)> {
    use std::os::unix::fs::PermissionsExt;

    let editor = directory.join("waiting-editor.sh");
    let started = directory.join("started");
    let go = directory.join("go");
    std::fs::write(
        &editor,
        format!(
            "#!/bin/sh\nprintf '%s' {text:?} > \"$1\"\n: > {started:?}\nwhile [ ! -f {go:?} ]; do sleep 0.05; done\n",
            started = started.display().to_string(),
            go = go.display().to_string(),
        ),
    )?;
    let mut permissions = std::fs::metadata(&editor)?.permissions();
    permissions.set_mode(0o700);
    std::fs::set_permissions(&editor, permissions)?;
    // A first start keeps the slow first exec of a new file out of the waits of the session.
    std::fs::write(&go, "")?;
    std::process::Command::new(&editor)
        .arg(directory.join("probe.txt"))
        .status()?;
    std::fs::remove_file(&go)?;
    std::fs::remove_file(&started)?;
    Ok((editor, started, go))
}

#[tokio::test]
async fn tui_takes_a_key_that_comes_right_after_the_editor_of_the_user_in_a_pseudo_terminal() {
    let directory = tempdir().unwrap();
    let (editor, started, go) = waiting_editor(directory.path(), "Edited in the editor").unwrap();
    let mut session = Session::launch(
        directory,
        "backend = \"mock\"\n",
        &["--mock"],
        &[("VISUAL", editor.as_os_str())],
        Path::new(env!("CARGO_BIN_EXE_agendr")),
        None,
    );
    session.wait_for(FIRST_FRAME_TITLE).await;
    session.press(b"n", "Create Event").await;
    session.press(b"Draft", "Draft").await;
    session.send(b"\x07").await;
    poll_until("the start of the editor", || {
        if started.exists() {
            Ok(())
        } else {
            Err(String::from("no start file"))
        }
    })
    .await;
    std::fs::write(&go, "").unwrap();
    // The second entry into the alternate screen is the resume after the editor. agendr then
    // waits for the signals of the edit before it reads keys again, so the key comes in raw
    // mode before the first read.
    poll_until("the resume after the editor", || {
        let output = std::fs::read(&session.transcript).unwrap_or_default();
        let entries = output
            .windows(8)
            .filter(|window| *window == b"\x1b[?1049h")
            .count();
        if entries >= 2 {
            Ok(())
        } else {
            Err(format!("{entries} entries into the alternate screen"))
        }
    })
    .await;
    session.send(b"!").await;
    session.wait_for("Edited in the editor!").await;
    // The first Ctrl-C asks to discard the unsaved draft. The second one quits.
    let status = session.quit(b"\x03\x03").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_takes_a_field_text_from_the_editor_of_the_user_in_a_pseudo_terminal() {
    let directory = tempdir().unwrap();
    let editor = fake_editor(directory.path(), "Edited in the editor").unwrap();
    let mut session = Session::launch(
        directory,
        "backend = \"mock\"\n",
        &["--mock"],
        &[("VISUAL", editor.as_os_str())],
        Path::new(env!("CARGO_BIN_EXE_agendr")),
        None,
    );
    session.wait_for(FIRST_FRAME_TITLE).await;
    session.press(b"n", "Create Event").await;
    session.press(b"Draft", "Draft").await;
    // Ctrl-G gives the terminal to the editor. agendr ignores the SIGINT of the edit, takes the
    // terminal back and draws the new title.
    let screen = session.press(b"\x07", "Edited in the editor").await;
    assert!(screen.contains("Create Event"), "{screen}");
    // agendr still runs and reads keys with its new event stream.
    session.press(b"!", "Edited in the editor!").await;
    // The first Ctrl-C asks to discard the unsaved draft. The second one quits.
    let status = session.quit(b"\x03\x03").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_ends_cleanly_on_sigint_before_and_after_an_edit_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    session.signal("INT");
    let status = session.quit(b"").await;
    assert!(status.success(), "{status:?}");

    let directory = tempdir().unwrap();
    let editor = fake_editor(directory.path(), "Edited in the editor").unwrap();
    let mut session = Session::launch(
        directory,
        "backend = \"mock\"\n",
        &["--mock"],
        &[("VISUAL", editor.as_os_str())],
        Path::new(env!("CARGO_BIN_EXE_agendr")),
        None,
    );
    session.wait_for(FIRST_FRAME_TITLE).await;
    session.press(b"n", "Create Event").await;
    session.press(b"\x07", "Edited in the editor").await;
    session.signal("QUIT");
    let status = session.quit(b"").await;
    assert!(status.success(), "{status:?}");
}
