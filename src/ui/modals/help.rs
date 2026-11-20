use crate::app::{App, Mode, PaletteCommand};
use crate::ui::text::display_width;
use ratatui::{Frame, layout::Rect, widgets::Paragraph};
use tuilibr::cells::to_u16;
use tuilibr::frame::{
    DIALOG_FRAME_COLUMNS, DIALOG_FRAME_ROWS, Section, column_rows, dialog_box, dialog_rect,
    section_lines,
};

/// The key that opens the command palette. The status bar also uses it as the query prefix.
pub(in crate::ui) const PALETTE_KEY: &str = ":";
/// The key that opens the help overlay.
const HELP_KEY: &str = "?";
/// The title of the Help box.
const TITLE: &str = "Keyboard Shortcuts";
/// The hint at the bottom of the Help box.
const HINT: &str = "j/k scroll · Esc close";
/// The columns between the longest key and the descriptions.
const HELP_KEY_GAP: u16 = 3;

/// The key help of every view and overlay. The Calendar Manager opens the same Help, so its keys
/// are sections of this list. The keys of a palette command come from the palette.
const HELP_SECTIONS: &[Section<'static>] = &[
    (
        "Navigation",
        &[
            ("h/l ←/→", "Agenda, days, fortnight and month: day"),
            ("", "Year: the cell left / right · Years: year"),
            ("j/k ↑/↓", "Agenda and days: event of the selected day"),
            ("", "Fortnight and month: week"),
            ("", "Year: the cell below / above · Years: ten years"),
            (
                "Enter",
                "Fortnight, month, year: 7 days from the selected day",
            ),
            ("", "Years: the Year of the selected year"),
            (PaletteCommand::Today.key_hint(), "Today"),
            ("+ = / -", "Zoom out / zoom in"),
            ("H/L", "Previous / next period of the zoom level"),
            ("Tab", "Next event of the selected day"),
            ("", "Not in the Year and the Years"),
        ],
    ),
    (
        "Events",
        &[
            (PaletteCommand::NewEvent.key_hint(), "New event"),
            (
                PaletteCommand::InsertEvent.key_hint(),
                "Insert line on the selected day",
            ),
            (PaletteCommand::EditEvent.key_hint(), "Edit selected event"),
            (
                PaletteCommand::DuplicateEvent.key_hint(),
                "Duplicate selected event",
            ),
            (
                PaletteCommand::DeleteEvent.key_hint(),
                "Delete selected event",
            ),
            ("u / Ctrl-R", "Undo / redo confirmed action"),
            ("Enter", "Open the selected event in the editor"),
            ("Alt-h/l", "Move selected event by one day"),
            ("Alt-j/k", "Move selected timed event by the time step"),
            ("J/K", "Make selected timed event longer / shorter"),
        ],
    ),
    (
        "Search, timeline & calendars",
        &[
            (PaletteCommand::Search.key_hint(), "Search events"),
            (PALETTE_KEY, "Command palette"),
            ("PgUp/PgDn", "Scroll the time grid of the day levels"),
            (
                PaletteCommand::CalendarManager.key_hint(),
                "Calendars: show, rename, recolor, create, delete",
            ),
            (PaletteCommand::Refresh.key_hint(), "Refresh"),
            (
                PaletteCommand::RetryVisibleRange.key_hint(),
                "Retry the visible range",
            ),
        ],
    ),
    (
        "Editor",
        &[
            ("Tab / ↑↓", "Field"),
            ("←→", "Choices"),
            ("o", "Open URL/location outside a text field"),
            ("Ctrl-S", "Save"),
            ("Esc", "Cancel"),
        ],
    ),
    (
        "VIEW: the editor of a calendar without write access",
        &[
            ("j/k ↑↓ Tab", "Scroll"),
            ("PgUp/PgDn", "Page"),
            ("o", "Open URL/location"),
            (HELP_KEY, "Help"),
            ("Esc", "Close"),
        ],
    ),
    (
        "Recurring",
        &[
            ("1", "This occurrence"),
            ("2", "This and future"),
            ("Esc", "Cancel"),
        ],
    ),
    (
        "Insert line",
        &[("Enter", "Editor"), ("Ctrl-S", "Save"), ("Esc", "Cancel")],
    ),
    (
        "Search",
        &[
            ("↑↓", "Result"),
            ("Enter", "Show in the Agenda"),
            ("Esc", "Close"),
        ],
    ),
    (
        "Palette",
        &[("↑↓", "Command"), ("Enter", "Run"), ("Esc", "Close")],
    ),
    (
        "Help",
        &[
            ("j/k", "Scroll"),
            ("PgUp/PgDn", "Page"),
            ("Home/End", "Start / end"),
            ("? / Esc", "Close"),
        ],
    ),
    (
        "Calendar Manager: the list",
        &[
            ("j/k ↑/↓", "Calendar"),
            ("Space", "Show or hide the calendar"),
            ("Enter", "Show or hide the calendar"),
            ("Tab / l", "Details pane"),
            ("c", "Create"),
            ("d", "Delete"),
            ("Esc / q", "Close"),
        ],
    ),
    (
        "Calendar Manager: the details",
        &[
            ("↑/↓", "Name / Color row"),
            ("j/k", "Row, outside the Name text"),
            ("←/→ Space", "Color"),
            ("Ctrl-S", "Save"),
            ("Tab / Esc", "List"),
            ("h", "List, outside the Name text"),
        ],
    ),
    (
        "Create calendar",
        &[
            ("Tab", "Field"),
            ("←/→", "Source"),
            ("Ctrl-S", "Save"),
            ("Esc", "Cancel"),
        ],
    ),
    (
        "Text fields",
        &[
            ("←→", "Character"),
            ("Alt-←→", "Word"),
            ("Home/End", "Start / end"),
            ("Ctrl-W/U/K", "Delete"),
            ("Ctrl-G", "$EDITOR"),
        ],
    ),
    (
        "Mouse",
        &[
            ("Click", "Select"),
            ("Drag", "Move through the same safe event workflow"),
            ("Click", "Calendar Manager: select, then show or hide"),
        ],
    ),
    (
        "General",
        &[
            (HELP_KEY, "This help"),
            ("q", "Quit in normal mode"),
            ("Esc", "Close overlays"),
        ],
    ),
];

/// The columns of the key column and the box size of the Help, so that the draw and the
/// scroll limit read the same numbers.
struct HelpGeometry {
    key_width: u16,
    size: (u16, u16),
}

impl HelpGeometry {
    /// Measures the sections once per frame: the longest key with the gap, the longest row,
    /// and every row with the frame of the box.
    fn of(sections: &[Section<'_>]) -> Self {
        let longest = |text: &str| to_u16(display_width(text));
        let rows = sections.iter().flat_map(|(_, keys)| keys.iter());
        let key_width = rows
            .clone()
            .map(|(key, _)| longest(key))
            .max()
            .unwrap_or(0)
            .saturating_add(HELP_KEY_GAP);
        let text_width = rows.map(|(_, text)| longest(text)).max().unwrap_or(0);
        let heading_width = sections
            .iter()
            .map(|(title, _)| longest(title))
            .max()
            .unwrap_or(0);
        let width = key_width
            .saturating_add(text_width)
            .max(heading_width)
            .saturating_add(DIALOG_FRAME_COLUMNS);
        let height = column_rows(sections).saturating_add(DIALOG_FRAME_ROWS);
        Self {
            key_width,
            size: (width, height),
        }
    }

    /// Gives the rows of the sections that do not fit into the box in `body`.
    fn scroll_limit(&self, sections: &[Section<'_>], body: Rect) -> u16 {
        column_rows(sections).saturating_sub(dialog_rect(body, self.size).height)
    }
}

/// Gives the largest Help scroll offset: the rows that do not fit into the box.
pub(in crate::ui) fn help_scroll_limit(app: &App, body: Rect) -> Option<u16> {
    (app.mode() == Mode::Help)
        .then(|| HelpGeometry::of(HELP_SECTIONS).scroll_limit(HELP_SECTIONS, body))
}

/// Draws the key help in the dialog box. The scroll offset ends at the last line.
pub(in crate::ui) fn draw_help(frame: &mut Frame<'_>, scroll: u16, body: Rect) {
    let geometry = HelpGeometry::of(HELP_SECTIONS);
    let start = scroll.min(geometry.scroll_limit(HELP_SECTIONS, body));
    let inner = dialog_box(frame, body, TITLE, geometry.size, Some(HINT));
    frame.render_widget(
        Paragraph::new(section_lines(HELP_SECTIONS, geometry.key_width)).scroll((start, 0)),
        inner,
    );
}

#[cfg(test)]
mod tests {
    use super::{HELP_SECTIONS, HelpGeometry};
    use crate::app::PaletteCommand;
    use ratatui::layout::Rect;
    use tuilibr::frame::{DIALOG_FRAME_ROWS, column_rows, dialog_rect};

    #[test]
    fn the_help_box_fits_a_terminal_of_78_columns() {
        // `dialog_box` keeps a margin of 2 columns at each side.
        assert!(HelpGeometry::of(HELP_SECTIONS).size.0 <= 78 - 4);
    }

    #[test]
    fn the_help_scroll_limit_is_the_column_rows_without_the_inner_height() {
        let geometry = HelpGeometry::of(HELP_SECTIONS);
        let body = Rect::new(0, 0, 120, 30);
        let inner = dialog_rect(body, geometry.size);
        assert_eq!(
            geometry.size.1,
            column_rows(HELP_SECTIONS) + DIALOG_FRAME_ROWS
        );
        assert_eq!(
            geometry.scroll_limit(HELP_SECTIONS, body),
            column_rows(HELP_SECTIONS) - inner.height
        );
        let tall = Rect::new(0, 0, 120, column_rows(HELP_SECTIONS) + 10);
        assert_eq!(geometry.scroll_limit(HELP_SECTIONS, tall), 0);
    }

    #[test]
    fn the_key_column_is_the_longest_key_and_the_gap() {
        // `u / Ctrl-R`, `j/k ↑↓ Tab` and `Ctrl-W/U/K` are the longest keys.
        assert_eq!(HelpGeometry::of(HELP_SECTIONS).key_width, 13);
    }

    #[test]
    fn the_help_shows_the_keys_of_the_palette_commands() {
        let keys = HELP_SECTIONS
            .iter()
            .flat_map(|(_, keys)| keys.iter().map(|(key, _)| *key))
            .collect::<Vec<_>>();
        let undo_redo = format!(
            "{} / {}",
            PaletteCommand::Undo.key_hint(),
            PaletteCommand::Redo.key_hint()
        );
        let zoom = format!(
            "{} = / {}",
            PaletteCommand::ZoomOut.key_hint(),
            PaletteCommand::ZoomIn.key_hint()
        );
        assert!(keys.contains(&undo_redo.as_str()), "{undo_redo}");
        assert!(keys.contains(&zoom.as_str()), "{zoom}");
    }
}
