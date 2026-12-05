//! The question row: the text and the answers of the confirm modals. The omnibox draws the row.
//! The handlers read their answer keys from the same value, so the row and the keys cannot differ.

use crate::{
    app::{App, Modal, event_form::RecurrenceMutationAction, history::MutationState},
    model::EventSpan,
};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use tuilibr::frame::{Choice, QuestionView, question_answer};

/// The answers of the discard question.
const DISCARD_ANSWERS: &[(char, &str)] = &[('y', "save"), ('n', "discard")];
/// The answer of the delete questions.
const DELETE_ANSWERS: &[(char, &str)] = &[('y', "delete")];
/// The answers of the scope question.
const SCOPE_ANSWERS: &[(char, &str)] = &[('1', "this occurrence"), ('2', "this and future")];

/// The question of the top modal, with the text that the row shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// The text before the answers.
    text: String,
    /// The answer keys and their labels.
    answers: &'static [(char, &'static str)],
    /// The label of Esc.
    cancel: &'static str,
}

impl Question {
    /// Gives the view that the shared row draws and the shared key rule reads.
    pub fn view(&self) -> QuestionView<'_> {
        QuestionView {
            text: &self.text,
            answers: self.answers,
            cancel: self.cancel,
        }
    }
}

/// Tells whether `key` is one of the plain `keys`: no release, no Ctrl and no Alt.
fn is_plain_key(key: &KeyEvent, keys: &[char]) -> bool {
    key.kind != KeyEventKind::Release
        && !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        && matches!(key.code, KeyCode::Char(pressed) if keys.contains(&pressed))
}

/// Gives `key` with a capital ASCII letter as its small letter. The answer keys match as typed,
/// so a question that accepts both cases folds the case before it reads the key.
pub(in crate::app) const fn folded_case(key: KeyEvent) -> KeyEvent {
    match key.code {
        KeyCode::Char(pressed) => KeyEvent {
            code: KeyCode::Char(pressed.to_ascii_lowercase()),
            ..key
        },
        _ => key,
    }
}

impl App {
    /// Gives the question of the top modal. It gives nothing when no question is open.
    pub fn question(&self) -> Option<Question> {
        let (text, answers, cancel) = match self.modal()? {
            Modal::DiscardConfirm => (
                "unsaved changes".to_owned(),
                DISCARD_ANSWERS,
                "keep editing",
            ),
            Modal::Delete(flow) => {
                // The delete acts on the event of the flow, not on the current selection.
                let title = self
                    .snapshot
                    .events
                    .iter()
                    .find(|event| event.id == flow.event_id)
                    .map_or("event", |event| event.display_title());
                let scope = match (flow.recurrence_scope.is_some(), flow.span()) {
                    (false, _) => "",
                    (true, EventSpan::ThisEvent) => " (this occurrence)",
                    (true, EventSpan::FutureEvents) => " (this and future)",
                };
                (format!("delete “{title}”{scope}"), DELETE_ANSWERS, "keep")
            }
            Modal::RecurringScope(pending) => {
                let verb = match pending.action {
                    RecurrenceMutationAction::Edit => "edit",
                    RecurrenceMutationAction::Delete { .. } => "delete",
                    RecurrenceMutationAction::Move(_) => "move",
                };
                (format!("{verb} recurring event"), SCOPE_ANSWERS, "cancel")
            }
            Modal::CalendarDeleteConfirm(confirmation) => {
                if self.mutation_state == MutationState::Deleting {
                    (
                        format!("deleting calendar “{}”…", confirmation.title),
                        &[][..],
                        "",
                    )
                } else {
                    (
                        format!(
                            "delete calendar “{}” (can remove its events)",
                            confirmation.title
                        ),
                        DELETE_ANSWERS,
                        "keep",
                    )
                }
            }
            _ => return None,
        };
        Some(Question {
            text,
            answers,
            cancel,
        })
    }

    /// Reads the answer that `key` gives to the open question. The keys in `cancel_keys` cancel
    /// like Esc. Every other key gives nothing, so the question stays.
    pub(in crate::app) fn question_choice(
        &self,
        key: &KeyEvent,
        cancel_keys: &[char],
    ) -> Option<Choice> {
        if is_plain_key(key, cancel_keys) {
            return Some(Choice::Cancel);
        }
        question_answer(key, &self.question()?.view())
    }
}
