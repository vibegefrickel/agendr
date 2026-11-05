//! The key text that the footer, the help overlay and the Calendar Manager share.
//!
//! A key that has a palette command takes its text from `PaletteCommand::key_hint`. The footer
//! uses its own short insert key. The constants hold the key text that more than one place shows.

use crate::app::PaletteCommand;

/// The key that opens the command palette.
pub(super) const PALETTE_KEY: &str = ":";
/// The key that opens the help overlay.
pub(super) const HELP_KEY: &str = "?";
/// The primary insert-line key in the footer. The palette and the Help also name `a`.
const INSERT_LINE_FOOTER_KEY: &str = "i";
/// The list selection keys.
pub(super) const SELECT_HINT: &str = "j/k select";
/// The date keys of the Agenda and the time grid.
pub(super) const DATE_HINT: &str = "h/l day";
/// The date keys of the day cells: the Fortnight, the Month and the Year level.
pub(super) const DAY_WEEK_HINT: &str = "h/l day · j/k week";
/// The zoom keys of every level.
pub(super) const ZOOM_HINT: &str = "+/- zoom";
/// The keys of the event form.
pub(super) const FORM_HINT: &str = "Tab / ↑↓ field · ←→ choices · Ctrl-S save · Esc cancel";
/// The keys of the recurring scope choice.
pub(super) const RECURRING_SCOPE_HINT: &str = "1 this occurrence · 2 this and future · Esc cancel";

/// Gives the keys that every calendar view shows at the end of its footer.
pub(super) fn global_hint() -> String {
    format!(
        "{} new · {} insert · {} search · {PALETTE_KEY} commands · {HELP_KEY} help",
        PaletteCommand::NewEvent.key_hint(),
        INSERT_LINE_FOOTER_KEY,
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
        assert_eq!(
            global_hint(),
            "n new · i insert · / search · : commands · ? help"
        );
        assert_eq!(event_action_hint(), "e edit · D duplicate · d delete");
    }
}
