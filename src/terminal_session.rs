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
use ratatui::{
    Terminal,
    backend::{Backend, CrosstermBackend},
};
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

    /// Gives the terminal to a child process such as the external editor.
    ///
    /// `resume` takes the terminal back. If a step fails, the drop still restores the terminal.
    #[expect(dead_code, reason = "a later step calls it around the external editor")]
    pub(crate) fn suspend(&mut self) -> io::Result<()> {
        leave_screen(self.terminal.backend_mut())?;
        self.terminal.show_cursor()?;
        disable_raw_mode()
    }

    /// Takes the terminal back after `suspend` and makes the next draw paint every cell.
    #[expect(dead_code, reason = "a later step calls it around the external editor")]
    pub(crate) fn resume(&mut self) -> io::Result<()> {
        enable_raw_mode()?;
        show_screen(self.terminal.backend_mut())?;
        repaint_on_next_draw(&mut self.terminal);
        Ok(())
    }
}

/// Empties both buffers of ratatui, because the screen is empty after `show_screen`.
///
/// The previous buffer still holds the last frame. Without a reset, the next draw writes only
/// the cells that differ from it. `Terminal::clear` asks for the cursor position, so it is no
/// option here.
fn repaint_on_next_draw<B: Backend>(terminal: &mut Terminal<B>) {
    terminal.current_buffer_mut().reset();
    terminal.swap_buffers();
}

/// Enters the alternate screen with an empty screen and the mouse capture.
fn show_screen(writer: &mut impl Write) -> io::Result<()> {
    // Clear through crossterm. The `Terminal::clear` of ratatui asks the terminal for the cursor
    // position, and a pseudo-terminal without a reader never answers.
    execute!(
        writer,
        EnterAlternateScreen,
        Clear(ClearType::All),
        EnableMouseCapture
    )
}

/// Leaves the alternate screen and stops the mouse capture, so that the shell gets them back.
fn leave_screen(writer: &mut impl Write) -> io::Result<()> {
    execute!(writer, LeaveAlternateScreen, DisableMouseCapture)
}

/// Runs the entry steps after raw mode. If one of them fails, restores the terminal.
///
/// The caller gives the raw mode step, so that a test can observe it without a real terminal.
fn enter_screen<W: Write, T>(
    writer: &mut W,
    create_terminal: impl FnOnce() -> io::Result<T>,
    leave_raw_mode: impl FnOnce() -> io::Result<()>,
) -> io::Result<T> {
    let entered = show_screen(writer).and_then(|()| create_terminal());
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
    let _ = leave_screen(writer);
    let _ = leave_raw_mode();
}

impl Drop for TerminalSession {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "Drop cannot return an error, and each restore step runs even when one fails"
    )]
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = leave_screen(self.terminal.backend_mut());
        let _ = self.terminal.show_cursor();
    }
}

#[cfg(test)]
mod tests {
    use super::{enter_screen, repaint_on_next_draw};
    use crossterm::{event::DisableMouseCapture, execute, terminal::LeaveAlternateScreen};
    use ratatui::{
        Terminal,
        backend::{Backend, TestBackend},
    };
    use std::{cell::Cell, io};

    /// The escape sequences that leave the alternate screen and stop mouse capture.
    fn restore_sequence() -> Vec<u8> {
        let mut sequence = Vec::new();
        execute!(sequence, LeaveAlternateScreen, DisableMouseCapture).unwrap();
        sequence
    }

    #[test]
    fn a_repaint_after_an_emptied_screen_draws_every_cell_again() {
        let mut terminal = Terminal::new(TestBackend::new(8, 1)).unwrap();
        let draw_title = |terminal: &mut Terminal<TestBackend>| {
            terminal
                .draw(|frame| frame.render_widget("Grüße", frame.area()))
                .unwrap();
        };
        draw_title(&mut terminal);
        terminal.backend_mut().clear().unwrap();

        repaint_on_next_draw(&mut terminal);
        draw_title(&mut terminal);

        terminal.backend().assert_buffer_lines(["Grüße   "]);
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
