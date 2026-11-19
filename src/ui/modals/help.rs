use crate::app::{App, Mode, PaletteCommand};
use crate::ui::text::{centered, display_width, fit_into, popup_block, wrap_words};
use crate::ui::theme::heading_style;
use ratatui::{
    Frame,
    layout::Rect,
    text::{Line, Span},
    widgets::{Block, Clear, Paragraph},
};

/// Gives the popup block and the text area of the Help, so that the draw and the limit agree.
fn help_frame(frame_area: Rect, body: Rect) -> (Rect, Block<'static>, Rect) {
    let area = fit_into(centered(frame_area, 72, 82), body);
    let block = popup_block(" Keyboard Shortcuts ");
    let inner = block.inner(area);
    (area, block, inner)
}

/// Gives the largest Help scroll offset: the rows that do not fit into the popup.
pub(in crate::ui) fn help_scroll_limit(app: &App, frame_area: Rect, body: Rect) -> Option<u16> {
    if app.mode() != Mode::Help {
        return None;
    }
    let (_, _, inner) = help_frame(frame_area, body);
    let limit = max_scroll(help_lines(usize::from(inner.width)).len(), inner);
    Some(u16::try_from(limit).unwrap_or(u16::MAX))
}

/// The rows that do not fit into the text area. One formula for the draw and the limit.
fn max_scroll(rows: usize, inner: Rect) -> usize {
    rows.saturating_sub(usize::from(inner.height))
}

/// Draws the key help. The scroll offset ends at the last line.
pub(in crate::ui) fn draw_help(frame: &mut Frame<'_>, scroll: u16, body: Rect) {
    let (area, block, inner) = help_frame(frame.area(), body);
    frame.render_widget(Clear, area);
    frame.render_widget(block, area);
    let lines = help_lines(usize::from(inner.width));
    let start = usize::from(scroll).min(max_scroll(lines.len(), inner));
    frame.render_widget(
        Paragraph::new(lines.into_iter().skip(start).collect::<Vec<_>>()),
        inner,
    );
}

/// One entry of the help overlay.
enum HelpEntry {
    /// A section title.
    Heading(&'static str),
    /// A key and what it does. The descriptions start in one column.
    Key(String, String),
    /// A line of text without a key column.
    Text(String),
    /// An empty line between the sections.
    Blank,
}

/// The key that opens the command palette. The message line also uses it as the query prefix.
pub(in crate::ui) const PALETTE_KEY: &str = ":";
/// The key that opens the help overlay.
const HELP_KEY: &str = "?";
/// The keys of the event form.
const FORM_KEYS: &str = "Tab / ↑↓ field · ←→ choices · Ctrl-S save · Esc cancel";
/// The answers of the recurring scope question.
const RECURRING_SCOPE_ANSWERS: &str = "1 this occurrence · 2 this and future · Esc cancel";

/// Gives the event action keys of the details overlay.
fn event_action_keys() -> String {
    format!(
        "{} edit · {} duplicate · {} delete",
        PaletteCommand::EditEvent.key_hint(),
        PaletteCommand::DuplicateEvent.key_hint(),
        PaletteCommand::DeleteEvent.key_hint(),
    )
}

/// The columns between the longest key and the descriptions.
const HELP_KEY_GAP: usize = 3;

/// Gives the help entries. The key text comes from the palette commands where one exists.
fn help_entries() -> Vec<HelpEntry> {
    use HelpEntry::{Blank, Heading, Key, Text};
    let key = |key: &str, description: &str| Key(key.to_owned(), description.to_owned());
    let command = |command: PaletteCommand, description: &str| key(command.key_hint(), description);
    let zoom = format!(
        "{} = / {}",
        PaletteCommand::ZoomOut.key_hint(),
        PaletteCommand::ZoomIn.key_hint()
    );
    vec![
        Heading("Navigation"),
        Text("Agenda and days: h/l or ←/→ day · j/k or ↑/↓ event of the selected day".into()),
        Text("Fortnight and month: h/l or ←/→ day · j/k or ↑/↓ week".into()),
        Text("Year: h/l or ←/→ the cell left / right · j/k or ↑/↓ the cell below / above".into()),
        Text("Years: h/l or ←/→ year · j/k or ↑/↓ ten years".into()),
        Text("Fortnight, month and year: Enter shows 7 days from the selected day".into()),
        Text("Years: Enter shows the Year of the selected year".into()),
        command(PaletteCommand::Today, "Today"),
        key(&zoom, "Zoom out / zoom in"),
        key("H/L", "Previous / next period of the zoom level"),
        key("Tab", "Next event of the selected day, not in the Year and the Years"),
        Blank,
        Heading("Events"),
        command(PaletteCommand::NewEvent, "New event"),
        command(
            PaletteCommand::InsertEvent,
            "Insert line on the selected day",
        ),
        command(PaletteCommand::EditEvent, "Edit selected event"),
        command(PaletteCommand::DuplicateEvent, "Duplicate selected event"),
        command(PaletteCommand::DeleteEvent, "Delete selected event"),
        key(
            &format!(
                "{} / {}",
                PaletteCommand::Undo.key_hint(),
                PaletteCommand::Redo.key_hint()
            ),
            "Undo / redo confirmed action",
        ),
        key("Enter", "Event details"),
        key("Alt-h/l", "Move selected event by one day"),
        key("Alt-j/k", "Move selected timed event by the time step"),
        key("J/K", "Make selected timed event longer / shorter"),
        Blank,
        Heading("Search, timeline & calendars"),
        command(PaletteCommand::Search, "Search events"),
        key(PALETTE_KEY, "Command palette"),
        key(
            "PgUp/PgDn",
            "Scroll the time grid of the day levels and the Fortnight",
        ),
        command(PaletteCommand::ToggleSidebar, "Calendar sidebar"),
        key("Space", "Show or hide the selected calendar in the sidebar"),
        key(
            "[ / ]",
            "Select the previous / next calendar in the sidebar",
        ),
        key("gc", "Calendar Manager: create, rename, color, delete"),
        command(PaletteCommand::Refresh, "Refresh"),
        command(PaletteCommand::RetryVisibleRange, "Retry the visible range"),
        Blank,
        Heading("Details, editor & mouse"),
        Text(format!(
            "Details: {} · o open URL/location · j/k scroll",
            event_action_keys()
        )),
        Text(format!("Editor: {FORM_KEYS}")),
        Text(format!("Recurring: {RECURRING_SCOPE_ANSWERS}")),
        Text("Insert line: Enter save · Ctrl-E details · Esc cancel".into()),
        Text("Search: ↑↓ result · Enter activate · Shift-Enter details · Esc close".into()),
        Text("Palette: ↑↓ command · Enter run · Esc close".into()),
        Text("Sidebar focus: j/k calendar · Space visibility · Esc return".into()),
        Text("Help: j/k scroll · PgUp/PgDn · Home/End · ? / Esc close".into()),
        Text(
            "Calendar Manager: j/k select · c create · e rename · C color · d delete · Enter details · Esc return"
                .into(),
        ),
        Text("Calendar forms: Tab field · ←/→ source · Ctrl-S save · Esc cancel".into()),
        Text(
            "Text fields: ←→ character · Alt-←→ word · Home/End start/end · Ctrl-W/U/K delete · Ctrl-G $EDITOR"
                .into(),
        ),
        Text("Mouse: click selects; drag moves through the same safe event workflow".into()),
        Blank,
        key(HELP_KEY, "This help"),
        key("q", "Quit in normal mode"),
        key("Esc", "Close overlays"),
    ]
}

/// Lays out the help in `width` columns: one key column, and wrapped descriptions to its right.
fn help_lines(width: usize) -> Vec<Line<'static>> {
    let entries = help_entries();
    let key_column = entries
        .iter()
        .filter_map(|entry| match entry {
            HelpEntry::Key(key, _) => Some(display_width(key)),
            _ => None,
        })
        .max()
        .unwrap_or(0)
        + HELP_KEY_GAP;
    let heading_style = heading_style();
    let mut lines = Vec::new();
    for entry in entries {
        match entry {
            HelpEntry::Heading(title) => lines.push(Line::from(Span::styled(title, heading_style))),
            HelpEntry::Blank => lines.push(Line::from("")),
            HelpEntry::Text(text) => {
                lines.extend(wrap_words(&text, width).into_iter().map(Line::from));
            }
            HelpEntry::Key(key, description) => {
                let wrapped = wrap_words(&description, width.saturating_sub(key_column).max(1));
                for (index, part) in wrapped.into_iter().enumerate() {
                    let label = if index == 0 { key.as_str() } else { "" };
                    let padding = key_column.saturating_sub(display_width(label));
                    lines.push(Line::from(format!("{label}{}{part}", " ".repeat(padding))));
                }
            }
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_help_aligns_every_key_row_and_wraps_into_the_description_column() {
        let lines = super::help_lines(53)
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>();
        assert!(lines.iter().all(|line| super::display_width(line) <= 53));
        let column = |key: &str| {
            let line = lines
                .iter()
                .find(|line| line.starts_with(&format!("{key} ")))
                .unwrap();
            let rest = line.strip_prefix(key).unwrap();
            line.len() - rest.trim_start().len()
        };
        // The longest key, `u / Ctrl-R`, and the gap of 3 set the column.
        assert_eq!(column("n"), 13);
        assert_eq!(column("+ = / -"), 13);
        assert_eq!(column("u / Ctrl-R"), 13);
        let space = lines
            .iter()
            .position(|line| line.starts_with("Space "))
            .unwrap();
        assert!(lines[space + 1].starts_with(&" ".repeat(13)));
        assert!(!lines.iter().any(|line| line.contains("read-only")));
    }
}
