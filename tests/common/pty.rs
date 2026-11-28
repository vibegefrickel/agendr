//! The pseudo-terminal harness: one agendr process behind `script`, and a virtual screen that
//! replays its transcript.

use std::{
    ffi::OsStr,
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
pub(crate) const FIRST_FRAME_TITLE: &str = "Architecture";

/// The longest wait for one condition. The limit is high, because the other tests load the
/// machine at the same time.
const WAIT_LIMIT: Duration = Duration::from_secs(10);

/// Polls `probe` until it gives a value, because the process under test runs at its own speed.
pub(crate) async fn poll_until<T>(
    description: &str,
    mut probe: impl FnMut() -> Result<T, String>,
) -> T {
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

/// The mark after each frame of agendr: the end of a synchronized update (DEC mode 2026).
const FRAME_END: &[u8] = b"\x1b[?2026l";

/// Cuts the output after the last complete frame. `script` copies a frame in several chunks,
/// and a read between two chunks shows a half-drawn screen.
pub(crate) fn complete_frames(output: &[u8]) -> &[u8] {
    output
        .windows(FRAME_END.len())
        .rposition(|window| window == FRAME_END)
        .map_or(&[], |start| &output[..start + FRAME_END.len()])
}

/// Replays terminal output on a virtual screen, because ratatui writes only the changed cells.
pub(crate) fn render_screen(output: &str) -> String {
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

/// An agendr process in a pseudo-terminal with its own config and data directory.
pub(crate) struct Session {
    child: Child,
    pub(crate) stdin: ChildStdin,
    pub(crate) transcript: PathBuf,
    pub(crate) data: PathBuf,
    _directory: TempDir,
}

impl Session {
    /// Starts agendr with the demo calendars and waits for the first frame with demo events.
    pub(crate) async fn start_mock() -> Self {
        let session = Self::start(tempdir().unwrap(), "backend = \"mock\"\n", &["--mock"]);
        session.wait_for(FIRST_FRAME_TITLE).await;
        session
    }

    /// Starts agendr through `script -F`. Without `-F`, `script` flushes the transcript only every
    /// 30 seconds, and the transcript stays empty while agendr runs.
    pub(crate) fn start(directory: TempDir, config: &str, arguments: &[&str]) -> Self {
        Self::start_with_log_filter(directory, config, arguments, None)
    }

    /// Starts agendr as `start` does. `log_filter` is the `AGENDR_LOG` value, `None` removes it.
    pub(crate) fn start_with_log_filter(
        directory: TempDir,
        config: &str,
        arguments: &[&str],
        log_filter: Option<&str>,
    ) -> Self {
        let environment = log_filter.map(|filter| ("AGENDR_LOG", OsStr::new(filter)));
        Self::launch(
            directory,
            config,
            arguments,
            environment.as_slice(),
            Path::new(env!("CARGO_BIN_EXE_agendr")),
            None,
        )
    }

    /// Starts `binary` as `start` does. `environment` sets variables for agendr. Without an
    /// entry, `AGENDR_LOG`, `VISUAL` and `EDITOR` are empty, so that no test opens the editor of
    /// the user. `working_directory` is the start folder, `None` keeps the folder of the test.
    /// Both decide where the helper search looks.
    pub(crate) fn launch(
        directory: TempDir,
        config: &str,
        arguments: &[&str],
        environment: &[(&str, &OsStr)],
        binary: &Path,
        working_directory: Option<&Path>,
    ) -> Self {
        let transcript = directory.path().join("terminal.log");
        let config_path = directory.path().join("config.toml");
        let data = directory.path().join("data");
        std::fs::write(&config_path, config).unwrap();
        let mut command = Command::new("script");
        command
            .env_remove("AGENDR_LOG")
            .env_remove("VISUAL")
            .env_remove("EDITOR")
            .envs(environment.iter().copied());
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

    /// Returns the screen of the last complete frame as lines of text.
    pub(crate) fn screen(&self) -> String {
        let output = std::fs::read(&self.transcript).unwrap_or_default();
        render_screen(&String::from_utf8_lossy(complete_frames(&output)))
    }

    /// Waits until the screen satisfies `condition`, and fails with the screen on timeout.
    pub(crate) async fn wait_until(
        &self,
        description: &str,
        condition: impl Fn(&str) -> bool,
    ) -> String {
        poll_until(description, || {
            let screen = self.screen();
            if condition(&screen) {
                Ok(screen)
            } else if screen.trim().is_empty() {
                Err(self.transcript_end())
            } else {
                Err(screen)
            }
        })
        .await
    }

    /// Gives the end of the raw transcript. Without a complete frame, the screen is empty, and
    /// the raw output tells why, for example a shell error about a missing binary.
    fn transcript_end(&self) -> String {
        let output = std::fs::read(&self.transcript).unwrap_or_default();
        let start = output.len().saturating_sub(600);
        format!(
            "no complete frame; the transcript has {} bytes and ends with:\n{:?}",
            output.len(),
            String::from_utf8_lossy(&output[start..])
        )
    }

    /// Waits until the screen shows `text`.
    pub(crate) async fn wait_for(&self, text: &str) -> String {
        self.wait_until(&format!("{text:?} on the screen"), |screen| {
            screen.contains(text)
        })
        .await
    }

    /// Writes keys to the terminal.
    pub(crate) async fn send(&mut self, keys: &[u8]) {
        self.stdin.write_all(keys).await.unwrap();
        self.stdin.flush().await.unwrap();
    }

    /// Writes keys, then waits for `text`. The text must be new, else the wait proves nothing.
    pub(crate) async fn press(&mut self, keys: &[u8], text: &str) -> String {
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
    pub(crate) async fn press_until_gone(&mut self, keys: &[u8], text: &str) -> String {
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

    /// Sends `signal` (a `kill` name such as `INT`) to agendr, the child of `script`.
    pub(crate) fn signal(&self, signal: &str) {
        let script = self.child.id().unwrap().to_string();
        let output = std::process::Command::new("pgrep")
            .args(["-P", &script])
            .output()
            .unwrap();
        let agendr = String::from_utf8(output.stdout).unwrap();
        let status = std::process::Command::new("kill")
            .arg(format!("-{signal}"))
            .arg(agendr.trim())
            .status()
            .unwrap();
        assert!(status.success(), "kill -{signal} {agendr} failed");
    }

    /// Writes the last keys and waits until agendr exits.
    pub(crate) async fn quit(&mut self, keys: &[u8]) -> ExitStatus {
        self.send(keys).await;
        let Ok(status) = tokio::time::timeout(WAIT_LIMIT, self.child.wait()).await else {
            panic!("agendr did not quit:\n{}", self.screen());
        };
        status.unwrap()
    }

    /// Reads the calendars and events that agendr wrote to its cache.
    pub(crate) fn cached_snapshot(&self) -> agendr::model::Snapshot {
        agendr::cache::Cache::open(self.data.join("mock-cache.sqlite3"))
            .unwrap()
            .load_snapshot()
            .unwrap()
    }

    /// Waits until the cache satisfies `condition` while agendr runs. If the screen shows no text
    /// for a saved change, use it, because the worker saves the cache after the success update.
    pub(crate) async fn wait_for_cache(
        &self,
        description: &str,
        condition: impl Fn(&agendr::model::Snapshot) -> bool,
    ) {
        let path = self.data.join("mock-cache.sqlite3");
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

impl Session {
    /// Returns the 1-based terminal column and row of the first cell of `text` on the screen.
    pub(crate) fn position_of(&self, text: &str) -> (usize, usize) {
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
    pub(crate) fn resize_columns(&self, columns: usize) {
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
pub(crate) fn mouse_report(code: u8, column: usize, row: usize, released: bool) -> Vec<u8> {
    let final_byte = if released { 'm' } else { 'M' };
    format!("\x1b[<{code};{column};{row}{final_byte}").into_bytes()
}
