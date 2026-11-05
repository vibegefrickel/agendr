//! End-to-end tests of the terminal. `script` allocates a real pseudo-terminal, so that the raw
//! mode and the event stream of Crossterm run without a mock.
//!
//! The tests do not wait for fixed delays. `script -F` writes the transcript after each output,
//! and the tests replay it on a virtual screen. Each step writes keys and then waits until the
//! screen shows the result. Thus no key arrives before raw mode, and no Esc arrives in one read
//! with the next key, where crossterm reads the two as Alt-key.

#![expect(
    unused_crate_dependencies,
    reason = "an integration test links every dependency of the package and uses only some"
)]

use std::{
    path::{Path, PathBuf},
    process::{ExitStatus, Stdio},
};
use tempfile::{TempDir, tempdir};
use tokio::{
    io::AsyncWriteExt,
    process::{Child, ChildStdin, Command},
    time::{Duration, Instant},
};
use unicode_width::UnicodeWidthChar;

/// The terminal width. When stdin is a pipe, `script` makes a 0x0 terminal, and agendr draws no
/// text into it.
const COLUMNS: usize = 120;
/// The terminal height.
const ROWS: usize = 40;
/// The interval between two reads of the transcript.
const POLL_INTERVAL: Duration = Duration::from_millis(20);
/// A demo title that the first Week frame shows in full. The selected stand-up is not usable,
/// because its selection marker and the box edges truncate it in a 120-column week.
const FIRST_FRAME_TITLE: &str = "Architecture";

/// The longest wait for one condition. The limit is high, because the other tests load the
/// machine at the same time.
const WAIT_LIMIT: Duration = Duration::from_secs(10);

/// Polls `probe` until it gives a value, because the process under test runs at its own speed.
async fn poll_until<T>(description: &str, mut probe: impl FnMut() -> Result<T, String>) -> T {
    let deadline = Instant::now() + WAIT_LIMIT;
    loop {
        match probe() {
            Ok(value) => return value,
            Err(state) => assert!(
                Instant::now() < deadline,
                "timeout after {WAIT_LIMIT:?} while waiting for {description}:\n{state}"
            ),
        }
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// Skips an OSC sequence up to BEL or ESC `\`, because its payload (a window title) is no
/// screen text.
fn skip_operating_system_command(characters: &mut std::str::Chars<'_>) {
    while let Some(character) = characters.next() {
        if character == '\u{7}' || (character == '\u{1b}' && characters.next() == Some('\\')) {
            return;
        }
    }
}

/// Replays terminal output on a virtual screen, because ratatui writes only the changed cells.
fn render_screen(output: &str) -> String {
    let blank = || vec![String::from(" "); COLUMNS];
    let mut cells = vec![blank(); ROWS];
    let (mut row, mut column) = (0, 0);
    let mut characters = output.chars();
    while let Some(character) = characters.next() {
        if character == '\u{1b}' {
            // A CSI sequence follows `[`. Any other escape is one character long.
            match characters.next() {
                Some('[') => {}
                Some(']') => {
                    skip_operating_system_command(&mut characters);
                    continue;
                }
                _ => continue,
            }
            let mut parameters = String::new();
            let command = characters.by_ref().find(|&control| {
                let is_final = ('@'..='~').contains(&control);
                if !is_final {
                    parameters.push(control);
                }
                is_final
            });
            match command {
                Some('H') => {
                    let mut position = parameters
                        .split(';')
                        .map(|number| number.parse::<usize>().unwrap_or(1).max(1) - 1);
                    row = position.next().unwrap_or(0);
                    column = position.next().unwrap_or(0);
                }
                Some('J') if parameters == "2" => cells = vec![blank(); ROWS],
                _ => {}
            }
            continue;
        }
        if character.is_control() {
            continue;
        }
        let Some(line) = cells.get_mut(row) else {
            continue;
        };
        let width = character.width().unwrap_or(0);
        if width == 0 {
            if let Some(previous) = column.checked_sub(1).and_then(|index| line.get_mut(index)) {
                previous.push(character);
            }
            continue;
        }
        if let Some(cell) = line.get_mut(column) {
            *cell = character.to_string();
        }
        if width == 2
            && let Some(cell) = line.get_mut(column + 1)
        {
            cell.clear();
        }
        column += width;
    }
    cells
        .iter()
        .map(|line| line.concat().trim_end().to_owned())
        .collect::<Vec<_>>()
        .join("\n")
}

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

/// A agendr process in a pseudo-terminal with its own config and data directory.
struct Session {
    child: Child,
    stdin: ChildStdin,
    transcript: PathBuf,
    data: PathBuf,
    _directory: TempDir,
}

#[expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "the harness runs only in the tests below, where a failed unwrap is the assertion"
)]
impl Session {
    /// Starts agendr with the demo calendars and waits for the first frame with demo events.
    async fn start_mock() -> Self {
        let session = Self::start(tempdir().unwrap(), "backend = \"mock\"\n", &["--mock"]);
        session.wait_for(FIRST_FRAME_TITLE).await;
        session
    }

    /// Starts agendr through `script -F`. Without `-F`, `script` flushes the transcript only every
    /// 30 seconds, and the transcript stays empty while agendr runs.
    fn start(directory: TempDir, config: &str, arguments: &[&str]) -> Self {
        Self::start_with_log_filter(directory, config, arguments, None)
    }

    /// Starts agendr as `start` does. `log_filter` is the `AGENDR_LOG` value, `None` removes it.
    fn start_with_log_filter(
        directory: TempDir,
        config: &str,
        arguments: &[&str],
        log_filter: Option<&str>,
    ) -> Self {
        Self::launch(
            directory,
            config,
            arguments,
            log_filter,
            Path::new(env!("CARGO_BIN_EXE_agendr")),
            None,
        )
    }

    /// Starts `binary` as `start_with_log_filter` does. `working_directory` is the start folder,
    /// `None` keeps the folder of the test. Both decide where the helper search looks.
    fn launch(
        directory: TempDir,
        config: &str,
        arguments: &[&str],
        log_filter: Option<&str>,
        binary: &Path,
        working_directory: Option<&Path>,
    ) -> Self {
        let transcript = directory.path().join("terminal.log");
        let config_path = directory.path().join("config.toml");
        let data = directory.path().join("data");
        std::fs::write(&config_path, config).unwrap();
        let mut command = Command::new("script");
        match log_filter {
            Some(filter) => command.env("AGENDR_LOG", filter),
            None => command.env_remove("AGENDR_LOG"),
        };
        if let Some(working_directory) = working_directory {
            command.current_dir(working_directory);
        }
        let mut child = command
            .arg("-q")
            .arg("-F")
            .arg(&transcript)
            .arg("sh")
            .arg("-c")
            .arg(format!(
                "stty cols {COLUMNS} rows {ROWS}; exec \"$AGENDR_BINARY\" \"$@\""
            ))
            .arg("sh")
            .args(arguments)
            .env("AGENDR_CONFIG", &config_path)
            .env("AGENDR_DATA_DIR", &data)
            .env_remove("AGENDR_SERVICE")
            .env("AGENDR_BINARY", binary)
            .env("TERM", "xterm-256color")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        Self {
            child,
            stdin,
            transcript,
            data,
            _directory: directory,
        }
    }

    /// Returns the current screen as lines of text.
    fn screen(&self) -> String {
        let output = std::fs::read(&self.transcript).unwrap_or_default();
        render_screen(&String::from_utf8_lossy(&output))
    }

    /// Waits until the screen satisfies `condition`, and fails with the screen on timeout.
    async fn wait_until(&self, description: &str, condition: impl Fn(&str) -> bool) -> String {
        poll_until(description, || {
            let screen = self.screen();
            if condition(&screen) {
                Ok(screen)
            } else {
                Err(screen)
            }
        })
        .await
    }

    /// Waits until the screen shows `text`.
    async fn wait_for(&self, text: &str) -> String {
        self.wait_until(&format!("{text:?} on the screen"), |screen| {
            screen.contains(text)
        })
        .await
    }

    /// Writes keys to the terminal.
    async fn send(&mut self, keys: &[u8]) {
        self.stdin.write_all(keys).await.unwrap();
        self.stdin.flush().await.unwrap();
    }

    /// Writes keys, then waits for `text`. The text must be new, else the wait proves nothing.
    async fn press(&mut self, keys: &[u8], text: &str) -> String {
        let before = self.screen();
        assert!(
            !before.contains(text),
            "{text:?} is on the screen before the keys {keys:?}:\n{before}"
        );
        self.send(keys).await;
        self.wait_for(text).await
    }

    /// Writes keys, then waits until `text` leaves the screen. Do not use a footer text here:
    /// a sync status replaces the footer for a short time.
    async fn press_until_gone(&mut self, keys: &[u8], text: &str) -> String {
        let before = self.screen();
        assert!(
            before.contains(text),
            "{text:?} is not on the screen before the keys {keys:?}:\n{before}"
        );
        self.send(keys).await;
        self.wait_until(&format!("no {text:?} on the screen"), |screen| {
            !screen.contains(text)
        })
        .await
    }

    /// Writes the last keys and waits until agendr exits.
    async fn quit(&mut self, keys: &[u8]) -> ExitStatus {
        self.send(keys).await;
        let Ok(status) = tokio::time::timeout(WAIT_LIMIT, self.child.wait()).await else {
            panic!("agendr did not quit:\n{}", self.screen());
        };
        status.unwrap()
    }

    /// Reads the calendars and events that agendr wrote to its cache.
    fn cached_snapshot(&self) -> agendr::model::Snapshot {
        agendr::cache::Cache::open(self.data.join("cache.sqlite3"))
            .unwrap()
            .load_snapshot()
            .unwrap()
    }

    /// Waits until the cache satisfies `condition` while agendr runs. Use it when the screen shows
    /// no text for a saved change, because the worker saves the cache after the success update.
    async fn wait_for_cache(
        &self,
        description: &str,
        condition: impl Fn(&agendr::model::Snapshot) -> bool,
    ) {
        let path = self.data.join("cache.sqlite3");
        poll_until(description, || {
            let snapshot = agendr::cache::Cache::open(&path)
                .and_then(|cache| cache.load_snapshot())
                .map_err(|error| error.to_string())?;
            if condition(&snapshot) {
                Ok(())
            } else {
                Err(format!("cached calendars: {:?}", snapshot.calendars))
            }
        })
        .await;
    }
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
    print(json.dumps({{"protocol": 2, "id": request["id"], "result": result}}), flush=True)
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
    use chrono::Datelike as _;
    let today = chrono::Local::now().date_naive();
    let next_month = today.checked_add_months(chrono::Months::new(1)).unwrap();
    let mut session = Session::start_mock().await;
    // The keys go through the PTY and not through App methods. They cover the real crossterm
    // event loop.
    // From the 7-day start, six steps reach Days(13), then the Fortnight and the Month.
    // The status bar names the zoom level, and the selected day when it is not today.
    let selected = if next_month.year() == today.year() {
        next_month.format("%a %-d %b").to_string()
    } else {
        next_month.format("%a %-d %b %Y").to_string()
    };
    session.press(b"++++++++", " NORMAL  MONTH ").await;
    session
        .press(b"L", &format!(" NORMAL  MONTH · sel {selected} "))
        .await;
    // Two more steps reach the Year, and the zoom stops there.
    session.press(b"++", "Mo Tu We Th Fr Sa Su").await;
    // `-` steps back to the Month, and `=` zooms out like `+`.
    session
        .press(b"-", &format!(" NORMAL  MONTH · sel {selected} "))
        .await;
    session.press(b"=", "Mo Tu We Th Fr Sa Su").await;
    session.press(b"gc", "Calendar Manager").await;
    session.press(b"j", "calendar-delete-test").await;
    session.press_until_gone(b"\x1b", "Calendar Manager").await;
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
    session.press(b"------", "● Team stand-up").await;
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
async fn tui_searches_cached_events_opens_details_and_returns_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    // The first Enter jumps to the cached result in the agenda. The second Enter opens details.
    session.press(b"/Team\r", "● Team stand-up").await;
    let details = session.press(b"\r", "Event Details").await;
    assert!(details.contains("Video call"), "{details}");
    session.press_until_gone(b"\x1b", "Event Details").await;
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
    let today = chrono::Local::now().date_naive();
    let mut session = Session::start_mock().await;
    let title = format!("New event on {}", today.format("%A, %-d %B %Y"));
    session.press(b"i", &title).await;
    session.press(b"Lunch", "> Lunch").await;
    session.press_until_gone(b"\x1b", &title).await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_cancels_editor_back_to_event_details_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    // Skip the recurring stand-up in the agenda. Open the details of a normal event, then its
    // editor. Cancel back to the details, close them and quit.
    session.press(b"------", "● Team stand-up").await;
    session.press(b"j", "▶  13:00").await;
    let details = session.press(b"\r", "Event Details").await;
    assert!(details.contains("Architecture review"), "{details}");
    session.press(b"e", "Edit Event").await;
    let details = session.press_until_gone(b"\x1b", "Edit Event").await;
    assert!(details.contains("Event Details"), "{details}");
    session.press_until_gone(b"\x1b", "Event Details").await;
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
    session.press(b"\x1b", "Save changes before closing?").await;
    session.press_until_gone(b"n", "Unsaved Changes").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_creates_a_calendar_in_the_manager_through_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    session.press(b"gc", "Calendar Manager").await;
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
    let manager = session.press(b"\x13", "☑ Calendar Created").await;
    assert!(!manager.contains("Create Calendar"), "{manager}");
    // Return through the manager before the quit, so that no `q` lands in a form field.
    session.press_until_gone(b"\x1b", "Calendar Manager").await;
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
    session.press(b"gc", "Calendar Manager").await;
    session.press(b"e", "Rename Calendar").await;
    session
        .press(b"\x7f\x7f\x7f\x7fWork Renamed", "Work Renamed")
        .await;
    // The list entry comes with the calendar list that the worker sends after the save.
    let manager = session.press(b"\x13", "☑ Work Renamed").await;
    assert!(!manager.contains("Rename Calendar"), "{manager}");
    session.press_until_gone(b"\x1b", "Calendar Manager").await;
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
    session.press(b"gc", "Calendar Manager").await;
    session.press(b"C", "Change Calendar Color").await;
    session
        .press(b"\x7f\x7f\x7f\x7f\x7f\x7f\x7f#FF5500", "#FF5500")
        .await;
    // The form closes on success. The new color shows no text, so the cache is the signal.
    session
        .press_until_gone(b"\x13", "Change Calendar Color")
        .await;
    session
        .wait_for_cache("the color #FF5500 of Work in the cache", |snapshot| {
            snapshot
                .calendars
                .iter()
                .any(|calendar| calendar.id == "work" && calendar.color == "#FF5500")
        })
        .await;
    session.press_until_gone(b"\x1b", "Calendar Manager").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_deletes_a_calendar_only_after_explicit_confirmation_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    // Open the Calendar Manager. The cache orders the mock metadata by account and title, so the
    // delete fixture follows Work.
    session.press(b"gc", "Calendar Manager").await;
    session.press(b"j", "calendar-delete-test").await;
    session.press(b"d", "Delete Calendar").await;
    // The first confirmation is cancelled. The second `d` and `y` show that the delete request
    // follows only an explicit consent.
    session.press_until_gone(b"n", "Delete Calendar").await;
    session.press(b"d", "Delete Calendar").await;
    // The list entry goes with the calendar list that the worker sends after the save.
    session.press_until_gone(b"y", "☑ Delete Test").await;
    session.press_until_gone(b"\x1b", "Calendar Manager").await;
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
    let selected_day = chrono::Local::now().date_naive();
    let expected_start = selected_day.and_hms_opt(14, 0, 0).unwrap();
    let mut session = Session::start_mock().await;
    session.press(b"a", "New event on").await;
    session
        .press(
            b"14:00 PTY insert @ Room / note IN work",
            "14:00 PTY insert @ Room / note IN work",
        )
        .await;
    session.press_until_gone(b"\r", "New event on").await;
    session
        .wait_for_cache("the inserted event in the cache", |snapshot| {
            snapshot.events.iter().any(|event| {
                let local_start = event.start.with_timezone(&chrono::Local).naive_local();
                event.title == "PTY insert"
                    && event.location == "Room"
                    && event.notes == "note"
                    && event.calendar_id == "work"
                    && !event.all_day
                    && local_start == expected_start
            })
        })
        .await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_cycles_recurrence_ends_and_renders_the_end_date_row_in_a_pseudo_terminal() {
    // A new event starts today, and agendr drops an end date before the start.
    let end_date = chrono::Local::now()
        .date_naive()
        .checked_add_months(chrono::Months::new(12))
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
            format!("\t{}", end_date.format("%Y-%m-%d")).as_bytes(),
            &format!("Repeats every day Until {}", end_date.format("%-d %b %Y")),
        )
        .await;
    // Return to Ends. Select After occurrences and enter a valid count.
    let form = session
        .press(b"\x1b[Z\x1b[C\t10", "Repeats every day For 10 occurrences")
        .await;
    assert!(form.contains("Occurrences:"), "{form}");
    // The mode switch leaves a changed draft. Discard it before the quit, so that the test shows a
    // normal end of the terminal session.
    session.press(b"\x1b", "Save changes before closing?").await;
    session.press_until_gone(b"n", "Unsaved Changes").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_opens_the_recurring_edit_scope_modal_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    // The deterministic mock's first event is the recurring Team stand-up.
    let modal = session.press(b"e", "Edit recurring event").await;
    assert!(modal.contains("This occurrence"), "{modal}");
    assert!(modal.contains("This and future events"), "{modal}");
    assert!(!modal.contains("Entire series"), "{modal}");
    session.press(b"1", "Edit Event").await;
    // The opened editor is clean, so Esc returns to the calendar before quit.
    session.press_until_gone(b"\x1b", "Edit Event").await;
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_cancels_the_recurring_delete_scope_modal_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    let modal = session.press(b"d", "Delete recurring event").await;
    assert!(modal.contains("This occurrence"), "{modal}");
    assert!(modal.contains("This and future events"), "{modal}");
    assert!(!modal.contains("Entire series"), "{modal}");
    session
        .press_until_gone(b"\x1b", "Delete recurring event")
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

#[expect(
    clippy::unwrap_used,
    clippy::panic,
    reason = "the harness runs only in the tests below, where a failed unwrap is the assertion"
)]
impl Session {
    /// Returns the 1-based terminal column and row of the first cell of `text` on the screen.
    fn position_of(&self, text: &str) -> (usize, usize) {
        let screen = self.screen();
        let (row, line) = screen
            .lines()
            .enumerate()
            .find(|(_, line)| line.contains(text))
            .unwrap_or_else(|| panic!("{text:?} is not on the screen:\n{screen}"));
        let column = line.split(text).next().unwrap().chars().count();
        (column + 1, row + 1)
    }

    /// Resizes the pseudo-terminal like a window change, so that agendr gets a `SIGWINCH`.
    fn resize_columns(&self, columns: usize) {
        let script_id = self.child.id().unwrap().to_string();
        let child = std::process::Command::new("pgrep")
            .args(["-P", &script_id])
            .output()
            .unwrap();
        let child_id = String::from_utf8(child.stdout).unwrap();
        let terminal = std::process::Command::new("ps")
            .args(["-o", "tty=", "-p", child_id.lines().next().unwrap()])
            .output()
            .unwrap();
        let terminal = String::from_utf8(terminal.stdout).unwrap();
        let status = std::process::Command::new("stty")
            .args(["-f", &format!("/dev/{}", terminal.trim()), "cols"])
            .arg(columns.to_string())
            .status()
            .unwrap();
        assert!(status.success(), "stty could not resize the terminal");
    }
}

/// An SGR mouse report with a 1-based position. `code` is the button and motion bits.
fn mouse_report(code: u8, column: usize, row: usize, released: bool) -> Vec<u8> {
    let final_byte = if released { 'm' } else { 'M' };
    format!("\x1b[<{code};{column};{row}{final_byte}").into_bytes()
}

#[tokio::test]
async fn tui_shows_the_offline_cache_when_the_helper_is_missing_in_a_pseudo_terminal() {
    // The helper search also looks next to the binary and below the start folder. A copy of the
    // binary in an empty folder finds no helper, so the test never reaches the real calendars.
    let directory = tempdir().unwrap();
    let binary = directory.path().join("agendr");
    std::fs::copy(env!("CARGO_BIN_EXE_agendr"), &binary).unwrap();
    let missing = directory.path().join("missing").join("agendr-service");
    let config = format!("service_path = {:?}\n", missing.display().to_string());
    let working_directory = directory.path().to_path_buf();
    let mut session = Session::launch(
        directory,
        &config,
        &[],
        None,
        &binary,
        Some(&working_directory),
    );
    // The long error text hides the end "showing offline cache" in the footer.
    session.wait_for("agendr-service not found").await;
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
    assert_eq!((after - before).num_minutes(), 120);
    let status = session.quit(b"q").await;
    assert!(status.success());
}

#[tokio::test]
async fn tui_redraws_with_the_new_size_after_a_resize_in_a_pseudo_terminal() {
    let mut session = Session::start_mock().await;
    session.press(b"c", "Calendars").await;
    // The sidebar hides when the terminal gets narrower than the content minimum.
    // The event loop has no resize arm. The catch-all arm wakes the loop, and `Terminal::draw`
    // calls `autoresize` itself. This test proves that a resize still redraws.
    session.resize_columns(60);
    session
        .wait_until("no sidebar on the narrow screen", |screen| {
            !screen.contains("Calendars")
        })
        .await;
    let status = session.quit(b"cq").await;
    assert!(status.success());
}
