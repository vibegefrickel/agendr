use super::prompt_line;
use crate::{
    app::{App, PaletteEntry, QueryList},
    model::Event,
    ui::{
        calendar_colors::CalendarColors,
        text::{centered, centered_fixed, fit_into, popup_block, popup_padding},
        theme::{emphasis_style, palette, selection_style},
    },
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph},
};

/// Draws the search input and the list of matching events.
pub(in crate::ui) fn draw_search(frame: &mut Frame<'_>, app: &App, search: &QueryList, body: Rect) {
    let area = fit_into(centered(frame.area(), 78, 72), body);
    frame.render_widget(Clear, area);
    let rows = Layout::vertical([Constraint::Length(3), Constraint::Min(3)]).split(area);
    frame.render_widget(
        Paragraph::new(prompt_line("/ ", &search.query)).block(
            Block::default()
                .title(" Global Search ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(palette().accent)),
        ),
        rows[0],
    );
    let results = app.resolve_search_results(search);
    let colors = CalendarColors::new(&app.snapshot.calendars);
    let items = results
        .iter()
        .map(|event| search_item(app, event, &colors))
        .collect::<Vec<_>>();
    let list = List::new(items)
        .block(
            Block::default()
                .title(format!(" {} results ", results.len()))
                .borders(Borders::LEFT | Borders::RIGHT | Borders::BOTTOM)
                .border_style(Style::default().fg(palette().border)),
        )
        .highlight_style(selection_style())
        .highlight_symbol("▶ ");
    let mut state = ListState::default().with_selected(if results.is_empty() {
        None
    } else {
        Some(search.selected)
    });
    frame.render_stateful_widget(list, rows[1], &mut state);
}

/// Builds one result row: the start, the title, a repeat mark and the calendar.
fn search_item(app: &App, event: &Event, colors: &CalendarColors) -> ListItem<'static> {
    let when = if let Some((start, end_exclusive)) = event.all_day_date_range() {
        let inclusive_end = end_exclusive.pred_opt().unwrap_or(start);
        if start == inclusive_end {
            format!("{} · all-day", start.format("%Y-%m-%d"))
        } else {
            format!(
                "{}–{} · all-day",
                start.format("%Y-%m-%d"),
                inclusive_end.format("%Y-%m-%d")
            )
        }
    } else {
        event
            .start
            .with_timezone(&app.clock.zone())
            .format(if app.config.time_format.eq_ignore_ascii_case("12h") {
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
        Span::styled(recurrence, Style::default().fg(palette().accent)),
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
    let area = fit_into(
        centered_fixed(
            frame.area(),
            frame
                .area()
                .width
                .saturating_mul(3)
                .saturating_div(4)
                .max(36),
            14.min(frame.area().height),
        ),
        body,
    );
    frame.render_widget(Clear, area);
    let rows = Layout::vertical([Constraint::Length(3), Constraint::Min(2)]).split(area);
    frame.render_widget(
        Paragraph::new(prompt_line("> ", &palette_state.query))
            .block(popup_block(" Command Palette ").padding(popup_padding(rows[0].height, 1))),
        rows[0],
    );
    let commands = app.palette_entries_for(&palette_state.query);
    let items = commands.iter().map(palette_item).collect::<Vec<_>>();
    let list = List::new(items)
        .block(
            Block::default()
                .borders(Borders::LEFT | Borders::RIGHT | Borders::BOTTOM)
                .border_style(Style::default().fg(palette().accent)),
        )
        .highlight_symbol("▶ ")
        .highlight_style(selection_style());
    let mut state = ListState::default().with_selected(if commands.is_empty() {
        None
    } else {
        Some(palette_state.selected)
    });
    frame.render_stateful_widget(list, rows[1], &mut state);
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
            Style::default().fg(palette().accent),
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
    use ratatui::{Terminal, backend::TestBackend};

    #[tokio::test]
    async fn a_search_result_shows_the_start_in_the_configured_12_hour_format() {
        let mut app = crate::ui::test_support::dense_day_app(1, false).await;
        app.config.time_format = "12h".into();
        let start = crate::ui::test_support::fixture_local_time(app.active_date, "14:30");
        app.snapshot.events[0].start = start;
        app.snapshot.events[0].end = start + chrono::Duration::hours(1);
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
        // No refresh follows: a draw that filters again would show one result.
        app.snapshot.events[0].title = "Zebra".into();
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = crate::ui::test_support::rendered(&terminal);
        assert!(contents.contains("2 results"), "{contents}");
    }
}
