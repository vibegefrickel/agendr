//! Edits a text in the editor of the user: `$VISUAL`, then `$EDITOR`, then `nvim`.
//!
//! `edit_text` does not touch the terminal. The editor needs the terminal for itself, so the
//! caller runs three steps: `TerminalSession::suspend`, then `edit_text`, then
//! `TerminalSession::resume`. The text goes through a temporary file with mode 0600, because
//! notes can hold private data. Each path out of `edit_text` erases that file.
//!
//! The caller must make sure of two more things while the editor runs:
//!
//! - No read of the crossterm `EventStream` is pending. Its poll thread reads the terminal and
//!   takes the keys from the editor. Drop the stream before the edit and make a new one after it.
//! - `Ctrl-C` and `Ctrl-\` do not stop agendr. `suspend` ends the raw mode, so the terminal sends
//!   SIGINT and SIGQUIT to agendr and the editor together. Some editors keep these signals on,
//!   for example `code --wait`. Without a handler, the signal ends agendr before it erases the
//!   file. `system(3)` ignores the two signals in the parent for the same reason.

use std::{
    env,
    ffi::{OsStr, OsString},
    fs::{self, OpenOptions},
    io::{self, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
};
use thiserror::Error;

/// The editor that agendr uses when `$VISUAL` and `$EDITOR` are empty.
const FALLBACK_EDITOR: &str = "nvim";

/// A failed edit. The `Display` text goes to the status line.
#[derive(Debug, Error)]
pub enum EditorError {
    #[error("no editor found: set $VISUAL or $EDITOR, or install nvim")]
    NoEditor,
    #[error("the editor exited with {0}")]
    Failed(ExitStatus),
    #[error("the editor could not start: {0}")]
    Start(io::Error),
    #[error("the temporary file of the editor failed: {0}")]
    File(io::Error),
}

/// Opens `text` in the editor of the user and returns the edited text.
///
/// If `multi_line` is `false`, the lines of the result join with one space.
pub fn edit_text(text: &str, multi_line: bool) -> Result<String, EditorError> {
    let command = editor_command(|name| env::var_os(name)).unwrap_or_default();
    edit_text_with(&command, text, multi_line)
}

/// Finds the editor command from the variables that `variable` reads.
///
/// The caller gives the lookup, so that a test does not change the process environment.
pub fn editor_command(variable: impl Fn(&str) -> Option<OsString>) -> Option<String> {
    ["VISUAL", "EDITOR"]
        .into_iter()
        .filter_map(|name| variable(name)?.into_string().ok())
        .find(|command| !command.trim().is_empty())
        .or_else(|| {
            variable("PATH")
                .filter(|path| program_in_path(FALLBACK_EDITOR, path))
                .map(|_| FALLBACK_EDITOR.to_owned())
        })
}

/// Opens `text` with the editor `command` and returns the edited text.
///
/// The command splits on whitespace: the first word is the program, the rest are arguments
/// before the file path (`code --wait`). An empty command gives `EditorError::NoEditor`. The
/// caller gives the command, so that a test can use a fake editor.
pub fn edit_text_with(command: &str, text: &str, multi_line: bool) -> Result<String, EditorError> {
    let mut words = command.split_whitespace();
    let program = words.next().ok_or(EditorError::NoEditor)?;
    let file = TemporaryFile::create(text).map_err(EditorError::File)?;
    let status = Command::new(program)
        .args(words)
        .arg(&file.path)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map_err(EditorError::Start)?;
    if !status.success() {
        return Err(EditorError::Failed(status));
    }
    let edited = fs::read_to_string(&file.path).map_err(EditorError::File)?;
    Ok(finish_text(&edited, multi_line))
}

/// Removes the final line break that editors add, and joins the lines of a one-line field.
///
/// A one-line field trims each line and skips empty lines, so that the lines join with one space.
fn finish_text(edited: &str, multi_line: bool) -> String {
    if multi_line {
        return edited.trim_end_matches(['\n', '\r']).to_owned();
    }
    edited
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Reports whether `PATH` holds an executable file `program`, before agendr writes a file.
fn program_in_path(program: &str, path: &OsStr) -> bool {
    env::split_paths(path).any(|directory| is_executable(&directory.join(program)))
}

/// Reports whether `path` is a file that a user can execute.
fn is_executable(path: &Path) -> bool {
    fs::metadata(path)
        .is_ok_and(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
}

/// A file only for the owner. Its drop erases it, so that no path out of an edit leaves it.
struct TemporaryFile {
    path: PathBuf,
}

impl TemporaryFile {
    /// Writes `text` to a new file that only the owner can read and write.
    fn create(text: &str) -> io::Result<Self> {
        let path = env::temp_dir().join(format!("agendr-{}.txt", uuid::Uuid::new_v4()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)?;
        let temporary = Self { path };
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        Ok(temporary)
    }
}

impl Drop for TemporaryFile {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "Drop cannot return an error, and the edit result is more important to the caller"
    )]
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

#[cfg(test)]
mod tests;
