//! The terminal session: raw mode and the alternate screen.

use anyhow::Result;
use crossterm::{
    event::{DisableMouseCapture, EnableMouseCapture},
    execute,
    terminal::{
        Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode,
        enable_raw_mode,
    },
};
use ratatui::{Terminal, backend::CrosstermBackend};
use std::io::{self, Stdout, Write};

/// The alternate screen in raw mode. Its drop restores the terminal, also after an error.
pub(crate) struct TerminalSession {
    pub(crate) terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalSession {
    pub(crate) fn enter() -> Result<Self> {
        enable_raw_mode()?;
        let terminal = enter_screen(
            &mut io::stdout(),
            || Terminal::new(CrosstermBackend::new(io::stdout())),
            disable_raw_mode,
        )?;
        Ok(Self { terminal })
    }
}

/// Runs the entry steps after raw mode and restores the terminal when one of them fails.
///
/// The caller gives the raw mode step, so that a test can observe it without a real terminal.
fn enter_screen<W: Write, T>(
    writer: &mut W,
    create_terminal: impl FnOnce() -> io::Result<T>,
    leave_raw_mode: impl FnOnce() -> io::Result<()>,
) -> io::Result<T> {
    // Clear through crossterm. The `Terminal::clear` of ratatui asks the terminal for the cursor
    // position, and a pseudo-terminal without a reader never answers.
    let entered = execute!(
        writer,
        EnterAlternateScreen,
        Clear(ClearType::All),
        EnableMouseCapture
    )
    .and_then(|()| create_terminal());
    if entered.is_err() {
        abandon_entry(writer, leave_raw_mode);
    }
    entered
}

/// Restores a partly entered terminal, because no `TerminalSession` exists yet to do it.
#[expect(
    clippy::let_underscore_must_use,
    reason = "the caller reports the entry error, and each restore step runs even when one fails"
)]
fn abandon_entry(writer: &mut impl Write, leave_raw_mode: impl FnOnce() -> io::Result<()>) {
    let _ = execute!(writer, LeaveAlternateScreen, DisableMouseCapture);
    let _ = leave_raw_mode();
}

impl Drop for TerminalSession {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "Drop cannot return an error, and each restore step runs even when one fails"
    )]
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(
            self.terminal.backend_mut(),
            LeaveAlternateScreen,
            DisableMouseCapture
        );
        let _ = self.terminal.show_cursor();
    }
}

#[cfg(test)]
mod tests {
    use super::enter_screen;
    use crossterm::{event::DisableMouseCapture, execute, terminal::LeaveAlternateScreen};
    use std::{cell::Cell, io};

    /// The escape sequences that leave the alternate screen and stop mouse capture.
    fn restore_sequence() -> Vec<u8> {
        let mut sequence = Vec::new();
        execute!(sequence, LeaveAlternateScreen, DisableMouseCapture).unwrap();
        sequence
    }

    #[test]
    fn a_failed_terminal_creation_restores_the_screen_the_mouse_and_raw_mode() {
        let mut screen = Vec::new();
        let raw_mode_left = Cell::new(false);

        let result = enter_screen(
            &mut screen,
            || Err::<(), _>(io::Error::other("no terminal size")),
            || {
                raw_mode_left.set(true);
                Ok(())
            },
        );

        assert!(result.is_err());
        assert!(screen.ends_with(&restore_sequence()));
        assert!(raw_mode_left.get());
    }

    #[test]
    fn a_successful_entry_keeps_the_alternate_screen_and_raw_mode() {
        let mut screen = Vec::new();
        let raw_mode_left = Cell::new(false);

        enter_screen(
            &mut screen,
            || Ok(()),
            || {
                raw_mode_left.set(true);
                Ok(())
            },
        )
        .unwrap();

        assert!(!screen.ends_with(&restore_sequence()));
        assert!(!raw_mode_left.get());
    }
}
