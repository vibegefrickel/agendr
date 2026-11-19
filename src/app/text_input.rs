//! The keys of the text fields and the external editor of the focused field.
//!
//! Every text input of agendr uses the same key map. The handler of a mode first takes its own
//! keys, for example `Enter`, `Esc` and `Tab`. Then it gives the key to `App::handle_text_key`.
//!
//! `Ctrl-G` opens the focused text in the external editor. The App owns no terminal and must not
//! block in a key handler. So the handler stores an `EditorRequest`, and the event loop runs the
//! editor and gives the result to `App::apply_editor_result`.

use crate::{
    app::{App, CalendarDetailsRow, CalendarManagerFocus, Modal, event_form::FormField},
    external_editor::EditorError,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use tuilibr::text_field::TextField;

/// Applies the edit of `key` to `field`, so that every input shares one key map.
///
/// Gives `None` for a key that is not a text edit, else whether the text changed. A cursor move
/// gives `Some(false)`, so that it does not mark a form as changed.
pub(in crate::app) fn edit_for_key(key: &KeyEvent, field: &mut TextField) -> Option<bool> {
    let before = field.text().to_owned();
    apply_key(key, field)?;
    Some(field.text() != before)
}

/// Runs the readline edit of `key`. `None` leaves the key to the handler of the mode.
fn apply_key(key: &KeyEvent, field: &mut TextField) -> Option<()> {
    let control = key.modifiers.contains(KeyModifiers::CONTROL);
    let alt = key.modifiers.contains(KeyModifiers::ALT);
    match (key.code, control, alt) {
        (KeyCode::Char(character), false, false) => field.insert(character),
        (KeyCode::Left, false, false) => field.move_left(),
        (KeyCode::Right, false, false) => field.move_right(),
        (KeyCode::Left | KeyCode::Char('b'), false, true) => field.move_word_left(),
        (KeyCode::Right | KeyCode::Char('f'), false, true) => field.move_word_right(),
        (KeyCode::Home, false, false) | (KeyCode::Char('a'), true, false) => field.move_start(),
        (KeyCode::End, false, false) | (KeyCode::Char('e'), true, false) => field.move_end(),
        (KeyCode::Backspace, false, false) | (KeyCode::Char('h'), true, false) => {
            field.delete_before()
        }
        (KeyCode::Delete, false, false) | (KeyCode::Char('d'), true, false) => field.delete_under(),
        (KeyCode::Char('w'), true, false) => field.delete_word_before(),
        (KeyCode::Char('u'), true, false) => field.delete_to_start(),
        (KeyCode::Char('k'), true, false) => field.delete_to_end(),
        _ => return None,
    };
    Some(())
}

/// Tells the key that opens the focused text in the external editor.
pub(in crate::app) fn is_editor_key(key: &KeyEvent) -> bool {
    key.code == KeyCode::Char('g')
        && key.modifiers.contains(KeyModifiers::CONTROL)
        && !key.modifiers.contains(KeyModifiers::ALT)
}

/// The text that the event loop opens in the external editor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditorRequest {
    pub text: String,
    /// Only the notes keep their lines. The editor joins the lines of every other field.
    pub multi_line: bool,
}

impl App {
    /// Gives a key to the focused text field: an edit of the key map, or the editor request.
    ///
    /// Gives `None` if no text field has the focus or if the key is not a text key. Else it
    /// gives whether the text changed.
    pub(in crate::app) fn handle_text_key(&mut self, key: &KeyEvent) -> Option<bool> {
        if is_editor_key(key) {
            let multi_line = self.focused_field_is_multi_line();
            let text = focused_text_field(self.modal_mut()?)?.text().to_owned();
            self.editor_request = Some(EditorRequest { text, multi_line });
            return Some(false);
        }
        let changed = edit_for_key(key, focused_text_field(self.modal_mut()?)?)?;
        if changed {
            self.after_text_change();
        }
        Some(changed)
    }

    /// Gives the open editor request to the event loop once.
    pub fn take_editor_request(&mut self) -> Option<EditorRequest> {
        self.editor_request.take()
    }

    /// Puts the text of the external editor into the field that asked for it.
    ///
    /// The cursor goes to the end of the text. A failed edit goes to the status line, and the
    /// field keeps its text.
    pub fn apply_editor_result(&mut self, result: Result<String, EditorError>) {
        match result {
            Ok(text) => {
                let Some(field) = self.modal_mut().and_then(focused_text_field) else {
                    return;
                };
                let before = field.text().to_owned();
                field.set_text(text);
                if field.text() != before {
                    self.after_text_change();
                }
            }
            Err(error) => {
                tracing::warn!(%error, "the external editor failed");
                self.set_error(capitalized(&error.to_string()));
            }
        }
    }

    /// Keeps the cursor of the focused field in a window of `width` columns.
    ///
    /// The renderer knows the width, so the viewport sync calls this before the draw.
    pub fn scroll_text_into_view(&mut self, width: usize) {
        if let Some(field) = self.modal_mut().and_then(focused_text_field) {
            field.scroll_into_view(width);
        }
    }

    /// Updates the state of the top overlay that follows its text.
    fn after_text_change(&mut self) {
        let clock = self.clock;
        match self.modal_mut() {
            Some(Modal::Search(search)) => {
                search.selected = 0;
                self.refresh_search_results();
            }
            Some(Modal::Palette(palette)) => palette.selected = 0,
            Some(Modal::Form(form)) => form.after_text_change(clock),
            _ => {}
        }
    }

    /// Tells whether the focused field keeps its lines in the external editor.
    fn focused_field_is_multi_line(&self) -> bool {
        matches!(self.modal(), Some(Modal::Form(form)) if form.field() == FormField::Notes)
    }
}

/// Finds the field of an overlay that receives the typed keys. This is the one list of the
/// text inputs.
fn focused_text_field(modal: &mut Modal) -> Option<&mut TextField> {
    match modal {
        Modal::InsertLine(field) | Modal::DateJump(field) => Some(field),
        Modal::Search(list) | Modal::Palette(list) => Some(&mut list.query),
        Modal::Form(form) => form.focused_text_field_mut(),
        Modal::CalendarCreate(form) => form.focused_text_field_mut(),
        Modal::CalendarManager(CalendarManagerFocus::Details(form))
            if form.row == CalendarDetailsRow::Name =>
        {
            Some(&mut form.name)
        }
        _ => None,
    }
}

/// Starts an error text with a capital letter, as the other texts of the status line do.
fn capitalized(text: &str) -> String {
    let mut characters = text.chars();
    characters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(characters).collect()
    })
}

#[cfg(test)]
mod tests;
