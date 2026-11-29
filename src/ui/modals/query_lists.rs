//! The result lists of the search and the palette. The omnibox holds the typed query, and the
//! list sits right above it, at the bottom of the body, like the list of a finder.

use crate::{
    app::{App, PaletteEntry, QueryList},
    model::Event,
    ui::{
        calendar_colors::CalendarColors,
        text::{dialog_share, time_text},
        theme::{emphasis_style, palette, selection_style},
    },
};
use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{List, ListItem, ListState},
};
use tuilibr::frame::{DIALOG_FRAME_ROWS, dialog_box};

/// Draws the list of matching events.
pub(in crate::ui) fn draw_search(frame: &mut Frame<'_>, app: &App, search: &QueryList, body: Rect) {
    let list_area = draw_list_box(
        frame,
        body,
        "Global Search",
        search_size(body),
        "↑↓ result · Enter show · Esc close",
    );
    let results = app.resolve_search_results(search);
    let colors = CalendarColors::new(&app.snapshot.calendars);
    // A query can match thousands of events, so only the rows of the list area get built. The
    // offset puts the selection on the last row, as the scroll of a `List` from offset 0 does.
    let rows = usize::from(list_area.height).max(1);
    let offset = search.selected.saturating_sub(rows - 1);
    let items = results
        .iter()
        .skip(offset)
        .take(rows)
        .map(|event| search_item(app, event, &colors))
        .collect::<Vec<_>>();
    let list = List::new(items)
        .highlight_style(selection_style())
        .highlight_symbol("▶ ");
    let mut state =
        ListState::default().with_selected((!results.is_empty()).then(|| search.selected - offset));
    frame.render_stateful_widget(list, list_area, &mut state);
}

/// Builds one result row: the start, the title, a repeat mark and the calendar.
fn search_item(app: &App, event: &Event, colors: &CalendarColors) -> ListItem<'static> {
    #[cfg(test)]
    crate::app::count_work(crate::app::FrameWork::SearchRows);
    let when = if let Some((start, end_exclusive)) = event.all_day_date_range() {
        let inclusive_end = end_exclusive.yesterday().unwrap_or(start);
        if start == inclusive_end {
            format!("{} · all-day", start.strftime("%Y-%m-%d"))
        } else {
            format!(
                "{}–{} · all-day",
                start.strftime("%Y-%m-%d"),
                inclusive_end.strftime("%Y-%m-%d")
            )
        }
    } else {
        let start = event.start.to_zoned_datetime(app.clock.zone());
        format!("{} {}", start.strftime("%Y-%m-%d"), time_text(app, &start))
    };
    let recurrence = if event.has_recurrence { "  ↻" } else { "" };
    let calendar = app.calendar(&event.calendar_id);
    ListItem::new(Line::from(vec![
        Span::styled(format!("{when}  "), Style::default().fg(palette().muted)),
        Span::styled(event.display_title().to_owned(), emphasis_style()),
        Span::styled(recurrence, Style::default().fg(palette().muted)),
        Span::styled(
            format!(
                "  {}",
                calendar.map_or("", |calendar| calendar.title.as_str())
            ),
            Style::default().fg(colors.of_event(event)),
        ),
    ]))
}

/// Draws the list of matching commands.
pub(in crate::ui) fn draw_palette(
    frame: &mut Frame<'_>,
    app: &App,
    palette_state: &QueryList,
    body: Rect,
) {
    let list_area = draw_list_box(
        frame,
        body,
        "Command Palette",
        palette_size(body),
        "↑↓ command · Enter run · Esc close",
    );
    let commands = app.palette_entries_for(palette_state.query.text());
    let items = commands.iter().map(palette_item).collect::<Vec<_>>();
    let list = List::new(items)
        .highlight_symbol("▶ ")
        .highlight_style(selection_style());
    let mut state = ListState::default().with_selected(if commands.is_empty() {
        None
    } else {
        Some(palette_state.selected)
    });
    frame.render_stateful_widget(list, list_area, &mut state);
}

/// Gives the size of the search box from the size of the body.
fn search_size(body: Rect) -> (u16, u16) {
    dialog_share(body, 78, 72)
}

/// The commands that the palette list shows without a scroll.
const PALETTE_LIST_ROWS: u16 = 10;

/// Gives the size of the palette box. The height holds `PALETTE_LIST_ROWS` commands.
fn palette_size(body: Rect) -> (u16, u16) {
    (
        body.width.saturating_mul(3).saturating_div(4).max(36),
        PALETTE_LIST_ROWS + DIALOG_FRAME_ROWS,
    )
}

/// Draws a list box at the bottom of the body, right above the bar, and gives the area of the
/// list inside it.
fn draw_list_box(
    frame: &mut Frame<'_>,
    body: Rect,
    title: &str,
    size: (u16, u16),
    hint: &str,
) -> Rect {
    let (area, size) = bottom_anchor(body, size);
    dialog_box(frame, area, title, size, Some(hint))
}

/// Gives the area and the size for `dialog_box`, so that the box ends on the last row of the
/// body. `dialog_box` centers a box that fits with one row of margin above and below it, so
/// the area starts one row above the box and ends one row under the body. The box never draws
/// into that last row.
fn bottom_anchor(body: Rect, (width, height): (u16, u16)) -> (Rect, (u16, u16)) {
    let height = height.min(body.height.saturating_sub(1));
    let area = Rect {
        y: body.bottom().saturating_sub(height).saturating_sub(1),
        height: height.saturating_add(2),
        ..body
    };
    (area, (width, height))
}

/// Builds one command row. A disabled command is muted and names its reason.
fn palette_item(entry: &PaletteEntry) -> ListItem<'static> {
    let label_style = if entry.enabled() {
        Style::default().fg(palette().text)
    } else {
        Style::default().fg(palette().muted)
    };
    let suffix = if entry.enabled() {
        String::new()
    } else {
        format!("  — {}", entry.unavailable_reason())
    };
    ListItem::new(Line::from(vec![
        Span::styled(entry.command.label(), label_style),
        Span::styled(
            if entry.command.key_hint().is_empty() {
                String::new()
            } else {
                format!("  [{}]", entry.command.key_hint())
            },
            Style::default().fg(palette().muted),
        ),
        Span::styled(suffix, Style::default().fg(palette().muted)),
    ]))
}

#[cfg(test)]
mod tests {
    use crate::{
        app::{FrameWork, Modal, QueryList, take_work_count},
        ui::draw,
    };
    use jiff::SignedDuration;
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};
    use tuilibr::frame::buffer;

    #[test]
    fn the_palette_box_shows_ten_commands_and_ends_on_the_last_row_of_the_body() {
        let body = Rect::new(0, 0, 120, 38);
        let (area, size) = super::bottom_anchor(body, super::palette_size(body));
        let list = tuilibr::frame::dialog_rect(area, size);
        assert_eq!(list.height, super::PALETTE_LIST_ROWS);
        assert_eq!(super::PALETTE_LIST_ROWS, 10);
        // The list, one padding row and the bottom border end on the last row of the body.
        assert_eq!(list.bottom() + 2, body.bottom());
    }

    #[test]
    fn a_box_taller_than_the_body_keeps_its_top_border_inside_the_body() {
        let body = Rect::new(0, 0, 80, 8);
        let (area, size) = super::bottom_anchor(body, (60, 30));
        assert_eq!(size, (60, 7));
        assert_eq!(area, Rect::new(0, 0, 80, 9));
        let list = tuilibr::frame::dialog_rect(area, size);
        // The top border on row 1, one padding row, the list, one padding row, the bottom border
        // on row 7.
        assert_eq!(list, Rect::new(13, 3, 54, 3));
    }

    #[tokio::test]
    async fn the_search_box_has_no_input_row_and_sits_right_above_the_bar() {
        let mut app = crate::ui::test_support::dense_day_app(2, false).await;
        app.enter_modal(Modal::Search(QueryList {
            query: "dense event".into(),
            ..QueryList::default()
        }));
        app.refresh_search_results();
        let buffer = crate::ui::test_support::render_buffer(&mut app, 120, 40);
        let (_, bottom) = buffer::find(&buffer, "╰").expect("the search box has a bottom border");
        // The body ends on row 37, above the bar on row 38 and the omnibox on row 39.
        assert_eq!(bottom, 37);
        let rows = buffer::rows(&buffer);
        // The box holds the two results and no input row. The omnibox holds the query.
        let first_row = rows
            .iter()
            .position(|row| row.contains("Global Search"))
            .unwrap();
        assert!(rows[first_row + 2].contains("Dense event"), "{rows:#?}");
        assert!(rows[39].starts_with("/dense event"), "{rows:#?}");
    }

    #[tokio::test]
    async fn a_search_result_shows_the_start_in_the_configured_12_hour_format() {
        let mut app = crate::ui::test_support::dense_day_app(1, false).await;
        app.config.time_format = "12h".into();
        let start = crate::ui::test_support::fixture_local_time(app.active_date, "14:30");
        app.snapshot.events[0].start = start;
        app.snapshot.events[0].end = start + SignedDuration::from_hours(1);
        app.enter_modal(Modal::Search(QueryList {
            query: "dense".into(),
            ..QueryList::default()
        }));
        app.refresh_search_results();
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = buffer::joined(terminal.backend().buffer());
        assert!(contents.contains("2:30 PM  Dense event 0"), "{contents}");
    }

    #[tokio::test]
    async fn the_search_draw_reads_the_stored_list_and_does_not_search() {
        let mut app = crate::ui::test_support::dense_day_app(2, false).await;
        app.enter_modal(Modal::Search(QueryList {
            query: "dense event".into(),
            ..QueryList::default()
        }));
        app.refresh_search_results();
        // No refresh follows. A draw that filters again shows one result.
        app.snapshot.events[0].title = "Zebra".into();
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = buffer::joined(terminal.backend().buffer());
        assert!(contents.contains("2 results"), "{contents}");
    }

    #[tokio::test]
    async fn the_search_builds_only_the_visible_rows_and_keeps_the_selection_in_view() {
        let mut app = crate::ui::test_support::dense_day_app(500, false).await;
        app.enter_modal(Modal::Search(QueryList {
            query: "dense".into(),
            selected: 300,
            result_indices: (0..500).collect(),
        }));
        take_work_count(FrameWork::SearchRows);
        let screen = crate::ui::test_support::render_buffer(&mut app, 120, 40);
        let built = take_work_count(FrameWork::SearchRows);
        assert!((1..40).contains(&built), "built {built} rows");
        let rows = buffer::rows(&screen);
        let selected = rows
            .iter()
            .position(|row| row.contains("▶ 2026"))
            .expect("the selected row is visible");
        assert!(
            rows[selected].contains("Dense event 300"),
            "{}",
            rows[selected]
        );
        // The selection sits on the last row of the list, with the rows before it above.
        assert!(rows[selected - 1].contains("Dense event 299"));
        assert!(!rows[selected + 1].contains("Dense event 301"));
    }
}
