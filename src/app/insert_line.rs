//! The insert line in the App: one input line that creates an event on the active date.

use crate::{
    app::{App, AppCommand, Modal, history::MutationState},
    insert_line::{self, InsertLineContext, InsertLineParseResult},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

impl App {
    /// Opens an empty insert line with a clean save state.
    pub(super) fn begin_insert_line(&mut self) {
        self.mutation_state = MutationState::Idle;
        self.enter_modal(Modal::InsertLine(String::new()));
    }

    /// Gives the parse result of the open insert line, or of an empty input.
    pub fn insert_line_preview(&self) -> InsertLineParseResult {
        let input = match self.modal() {
            Some(Modal::InsertLine(input)) => input.as_str(),
            _ => "",
        };
        insert_line::parse(
            input,
            InsertLineContext {
                date: self.active_date,
                zone: self.clock.zone(),
                event: &self.config.event,
                calendars: &self.snapshot.calendars,
            },
        )
    }

    /// Edits the insert line. `Esc` closes it. The save with `Enter` or `Ctrl-S` and the full
    /// editor with `Ctrl-E` come in phase 2.
    pub(super) fn handle_insert_line(&mut self, key: KeyEvent) -> Option<AppCommand> {
        let control = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => {
                self.leave_modal();
                self.mutation_state = MutationState::Idle;
            }
            KeyCode::Backspace => {
                if let Some(Modal::InsertLine(input)) = self.modal_mut() {
                    input.pop();
                }
            }
            KeyCode::Char(character) if !control => {
                if let Some(Modal::InsertLine(input)) = self.modal_mut() {
                    input.push(character);
                }
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use crate::app::{Modal, Mode, UserAction, test_support::app_with_mock_events};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    #[tokio::test]
    async fn i_opens_an_empty_insert_line() {
        let (mut app, _) = app_with_mock_events().await;
        app.handle_key(KeyEvent::new(KeyCode::Char('i'), KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::InsertLine);
        assert!(matches!(app.modal(), Some(Modal::InsertLine(input)) if input.is_empty()));
    }

    #[tokio::test]
    async fn the_insert_line_edits_its_text_and_closes_on_escape() {
        let (mut app, _) = app_with_mock_events().await;
        app.execute_action(UserAction::InsertEvent);
        for character in "Lunch!".chars() {
            app.handle_key(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE));
        }
        app.handle_key(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert!(matches!(app.modal(), Some(Modal::InsertLine(input)) if input == "Lunch"));
        assert_eq!(
            app.insert_line_preview().warnings,
            ["The insert line comes in phase 2"]
        );

        // The save and the full editor come in phase 2. The keys keep the line open.
        for key in [
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL),
            KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL),
        ] {
            assert!(app.handle_key(key).is_none());
            assert!(matches!(app.modal(), Some(Modal::InsertLine(input)) if input == "Lunch"));
        }

        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Normal);
    }
}
