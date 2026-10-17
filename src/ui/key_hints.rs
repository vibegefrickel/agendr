//! The key text that the footer, the help overlay and the Calendar Manager share.
//!
//! A key that has a palette command takes its text from `PaletteCommand::key_hint`. The
//! constants hold the key text that more than one place shows.

use crate::app::PaletteCommand;

/// The key that opens the command palette.
pub(super) const PALETTE_KEY: &str = ":";
/// The key that opens the help overlay.
pub(super) const HELP_KEY: &str = "?";
/// The list selection keys.
pub(super) const SELECT_HINT: &str = "j/k select";
/// The date keys of the Day and the Agenda view.
pub(super) const DATE_HINT: &str = "h/l date";
/// The grid keys of the Week and the Month view.
pub(super) const DAY_WEEK_HINT: &str = "h/l day · j/k week";
/// The scroll keys of the Day and the Week timeline.
pub(super) const TIMELINE_HINT: &str = "PgUp/Dn timeline";
/// The keys of the event form.
pub(super) const FORM_HINT: &str = "Tab / ↑↓ field · ←→ choices · Ctrl-S save · Esc cancel";
/// The keys of the recurring scope choice.
pub(super) const RECURRING_SCOPE_HINT: &str = "1 this occurrence · 2 this and future · Esc cancel";

/// Gives the keys that every calendar view shows at the end of its footer.
pub(super) fn global_hint() -> String {
    format!(
        "{} new · {} search · {PALETTE_KEY} commands · {HELP_KEY} help",
        PaletteCommand::NewEvent.key_hint(),
        PaletteCommand::Search.key_hint(),
    )
}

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
        assert_eq!(global_hint(), "n new · / search · : commands · ? help");
        assert_eq!(event_action_hint(), "e edit · D duplicate · d delete");
    }
}
