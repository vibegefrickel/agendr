//! The key text that the help overlay, the Calendar Manager and the message line share.
//!
//! A key that has a palette command takes its text from `PaletteCommand::key_hint`. The constants
//! hold the key text that more than one place shows.

use crate::app::PaletteCommand;

/// The key that opens the command palette. The message line also uses it as the query prefix.
pub(super) const PALETTE_KEY: &str = ":";
/// The key that opens the help overlay.
pub(super) const HELP_KEY: &str = "?";
/// The list selection keys.
pub(super) const SELECT_HINT: &str = "j/k select";
/// The keys of the event form.
pub(super) const FORM_HINT: &str = "Tab / ↑↓ field · ←→ choices · Ctrl-S save · Esc cancel";
/// The keys of the recurring scope choice.
pub(super) const RECURRING_SCOPE_HINT: &str = "1 this occurrence · 2 this and future · Esc cancel";

/// Gives the event action keys of the details overlay.
pub(super) fn event_action_hint() -> String {
    format!(
        "{} edit · {} duplicate · {} delete",
        PaletteCommand::EditEvent.key_hint(),
        PaletteCommand::DuplicateEvent.key_hint(),
        PaletteCommand::DeleteEvent.key_hint(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shared_hints_keep_the_text_on_screen() {
        assert_eq!(event_action_hint(), "e edit · D duplicate · d delete");
    }
}
