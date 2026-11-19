use crate::{
    app::{App, PaletteEntry, QueryList},
    model::Event,
    ui::{
        calendar_colors::CalendarColors,
        text::{DIALOG_FRAME, dialog_share, input_view},
        theme::{active_style, emphasis_style, palette, selection_style},
    },
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
};
use tuilibr::frame::{TextFieldView, dialog_box, dialog_rect, draw_text_field, text_field_width};
use tuilibr::text_field::TextField;

/// Draws the search input, the count and the list of matching events.
pub(in crate::ui) fn draw_search(frame: &mut Frame<'_>, app: &App, search: &QueryList, body: Rect) {
    let inner = dialog_box(
        frame,
        body,
        "Global Search",
        search_size(body),
        Some("↑↓ result · Enter show · Esc close"),
    );
    let [input, count, list_area] = query_rows(inner);
    draw_text_field(frame, input, &prompt_row("/ ", &search.query));
    let results = app.resolve_search_results(search);
    frame.render_widget(
        Paragraph::new(format!("{} results", results.len()))
            .style(Style::default().fg(palette().muted)),
        count,
    );
    let colors = CalendarColors::new(&app.snapshot.calendars);
    let items = results
        .iter()
        .map(|event| search_item(app, event, &colors))
        .collect::<Vec<_>>();
    let list = List::new(items)
        .highlight_style(selection_style())
        .highlight_symbol("▶ ");
    let mut state = ListState::default().with_selected(if results.is_empty() {
        None
    } else {
        Some(search.selected)
    });
    frame.render_stateful_widget(list, list_area, &mut state);
}

/// Builds one result row: the start, the title, a repeat mark and the calendar.
fn search_item(app: &App, event: &Event, colors: &CalendarColors) -> ListItem<'static> {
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
        event
            .start
            .to_zoned_datetime(app.clock.zone())
            .strftime(if app.config.time_format.eq_ignore_ascii_case("12h") {
                "%Y-%m-%d %I:%M %p"
            } else {
                "%Y-%m-%d %H:%M"
            })
            .to_string()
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

/// Draws the palette input and the list of matching commands.
pub(in crate::ui) fn draw_palette(
    frame: &mut Frame<'_>,
    app: &App,
    palette_state: &QueryList,
    body: Rect,
) {
    let inner = dialog_box(
        frame,
        body,
        "Command Palette",
        palette_size(body),
        Some("↑↓ command · Enter run · Esc close"),
    );
    let [input, _, list_area] = query_rows(inner);
    draw_text_field(frame, input, &prompt_row("> ", &palette_state.query));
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

/// Gives the columns of the search query, so that the viewport sync scrolls it.
pub(in crate::ui) fn search_input_width(search: &QueryList, body: Rect) -> usize {
    let [input, _, _] = query_rows(dialog_rect(body, search_size(body)));
    text_field_width(input, &prompt_row("/ ", &search.query).prefix)
}

/// Gives the columns of the palette query, so that the viewport sync scrolls it.
pub(in crate::ui) fn palette_input_width(palette_state: &QueryList, body: Rect) -> usize {
    let [input, _, _] = query_rows(dialog_rect(body, palette_size(body)));
    text_field_width(input, &prompt_row("> ", &palette_state.query).prefix)
}

/// Gives the size of the search box, so that the draw and the input width agree.
fn search_size(body: Rect) -> (u16, u16) {
    dialog_share(body, 78, 72)
}

/// The commands that the palette list shows without a scroll.
const PALETTE_LIST_ROWS: u16 = 10;

/// Gives the size of the palette box, so that the draw and the input width agree. The height
/// holds the input row, one row below it and `PALETTE_LIST_ROWS` commands.
fn palette_size(body: Rect) -> (u16, u16) {
    (
        body.width.saturating_mul(3).saturating_div(4).max(36),
        PALETTE_LIST_ROWS + 2 + DIALOG_FRAME,
    )
}

/// Splits the inner rect of a query box into the input row, one row below it and the list.
fn query_rows(inner: Rect) -> [Rect; 3] {
    Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(inner)
}

/// Builds a prompt row: the bold prefix and the typed query.
fn prompt_row<'a>(prefix: &'static str, query: &'a TextField) -> TextFieldView<'a> {
    input_view(
        Span::styled(prefix, active_style()),
        query,
        Style::default().fg(palette().text),
    )
}

/// Builds one command row. A disabled command is muted and names its reason.
fn palette_item(entry: &PaletteEntry) -> ListItem<'static> {
    let label_style = if entry.enabled {
        Style::default().fg(palette().text)
    } else {
        Style::default().fg(palette().muted)
    };
    let suffix = if entry.enabled {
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
        app::{Modal, QueryList},
        ui::draw,
    };
    use jiff::SignedDuration;
    use ratatui::{Terminal, backend::TestBackend, layout::Rect};

    #[test]
    fn the_palette_box_shows_ten_commands_below_the_input() {
        let body = Rect::new(0, 0, 120, 39);
        let [_, _, list] = super::query_rows(super::dialog_rect(body, super::palette_size(body)));
        assert_eq!(list.height, super::PALETTE_LIST_ROWS);
        assert_eq!(super::PALETTE_LIST_ROWS, 10);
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
        let contents = crate::ui::test_support::rendered(&terminal);
        assert!(contents.contains("02:30 PM  Dense event 0"), "{contents}");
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
        let contents = crate::ui::test_support::rendered(&terminal);
        assert!(contents.contains("2 results"), "{contents}");
    }
}
