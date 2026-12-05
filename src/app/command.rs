//! The command line (`:`): the table of the commands, Tab completion and the run of a command.
//! `tuilibr::frame` parses and completes the line, so that every app reads its table the same way.

use crate::app::{App, AppCommand, Modal, action::UserAction, search::parse_date_jump_on};
use crossterm::event::{KeyCode, KeyEvent};
use tuilibr::frame::{CommandSpec, complete_command, parse_command};

/// What a command line can run: the rare, the destructive and the parameterized actions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Goes to the date after the name, or opens the date line without one.
    Date,
    /// Deletes the selected event.
    Delete,
    /// Shows the commands at the end of the Help.
    Help,
}

/// Every command by its name, in the order that the completion lists them.
pub const COMMANDS: [CommandSpec<'static, Command>; 3] = [
    CommandSpec {
        name: "date",
        about: "go to a date, or open the date line without one",
        asks: false,
        takes_args: true,
        command: Command::Date,
    },
    CommandSpec {
        name: "delete",
        about: "delete the selected event (:delete! asks nothing)",
        asks: true,
        takes_args: false,
        command: Command::Delete,
    },
    CommandSpec {
        name: "help",
        about: "show this list",
        asks: false,
        takes_args: false,
        command: Command::Help,
    },
];

impl App {
    /// Edits the command line. Tab completes the name, Enter runs the line, Esc closes it.
    pub(in crate::app) fn handle_command_line(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let Some(Modal::Command(field)) = self.modal_mut() else {
            return None;
        };
        match key.code {
            KeyCode::Esc => self.leave_modal(),
            KeyCode::Tab => {
                let (text, _) = complete_command(&COMMANDS, field.text());
                field.set_text(text);
            }
            KeyCode::Enter => {
                let line = field.text().to_owned();
                self.leave_modal();
                return self.run_command_line(&line);
            }
            _ => {
                self.handle_text_key(&key);
            }
        }
        None
    }

    /// Runs the typed line, or shows in the status row why it runs nothing.
    fn run_command_line(&mut self, line: &str) -> Option<AppCommand> {
        let parsed = match parse_command(&COMMANDS, line) {
            Ok(parsed) => parsed?,
            Err(error) => {
                self.set_error(error.to_string());
                return None;
            }
        };
        match parsed.command {
            Command::Date if parsed.args.is_empty() => {
                self.execute_action(UserAction::OpenDateJump)
            }
            Command::Date => {
                if let Some(date) = parse_date_jump_on(parsed.args, self.clock.today()) {
                    return self.execute_action(UserAction::GoToDate(date));
                }
                self.set_error(format!("not a date: {}", parsed.args));
                None
            }
            Command::Delete => self.selected_event_action(|id| UserAction::DeleteEvent {
                id,
                ask: !parsed.bang,
            }),
            Command::Help => {
                // The draw moves the offset back to the last row, where the commands stand.
                self.enter_modal(Modal::Help { scroll: u16::MAX });
                None
            }
        }
    }
}
