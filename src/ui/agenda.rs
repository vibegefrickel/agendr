use super::text::{content_block, draw_empty, time_text};
use super::theme::{emphasis_style, event_color, heading_style, palette, selection_style};
use crate::{
    app::{AgendaAnchor, App},
    layout::{AgendaRow, AgendaRows},
    model::Event,
};
use chrono::NaiveDate;

use ratatui::{
    Frame,
    layout::Rect,
    style::Style,
    text::{Line, Span},
    widgets::{List, ListItem, ListState},
};

/// Draws the agenda list. The log lines use `trace`, because they hold event titles and come with
/// each frame.
pub(super) fn draw_agenda(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let block = content_block();
    let events = app.visible_events();
    if events.is_empty() {
        let inner = block.inner(area);
        frame.render_widget(block, area);
        draw_empty(
            frame,
            inner,
            "Nothing scheduled",
            "Press n to create an event",
        );
        return;
    }
    let today = app.clock.today();
    let agenda = AgendaRows::new(app, &events);
    let mut items = Vec::new();
    let mut grouped_rows = 0usize;
    for row in &agenda.rows {
        match *row {
            AgendaRow::Date(date) => {
                tracing::trace!(row = items.len(), %date, "agenda date header");
                items.push(date_header_item(date, today));
                grouped_rows += 1;
            }
            AgendaRow::Event { date, event_index } => {
                let event = events[event_index];
                tracing::trace!(
                    row = items.len(),
                    %date,
                    event_index,
                    event_id = ?event.id,
                    title = ?event.title,
                    selected = event_index == app.selected_event,
                    "agenda event row"
                );
                items.push(event_item(app, event, date));
            }
        }
    }
    tracing::trace!(
        input_events = events.len(),
        grouped_rows,
        rendered_rows = items.len(),
        viewport_rows = block.inner(area).height,
        "agenda render"
    );
    let viewport_rows = block.inner(area).height;
    let total_rows = items.len();
    let list = List::new(items)
        .block(block)
        .highlight_style(selection_style())
        .highlight_symbol("▶");
    let selected_list_index = agenda.first_row_of(app.selected_event).filter(|row| {
        app.agenda_anchor != AgendaAnchor::Today || *row < usize::from(viewport_rows)
    });
    let mut state = ListState::default().with_selected(selected_list_index);
    tracing::trace!(
        selected_event = app.selected_event,
        ?selected_list_index,
        offset_before = state.offset(),
        total_rows,
        viewport_rows,
        "agenda state"
    );
    frame.render_stateful_widget(list, area, &mut state);
    tracing::trace!(offset_after = state.offset(), "agenda state");
}

/// Builds the header of a day. A day near today gets a relative name.
fn date_header_item(date: NaiveDate, today: NaiveDate) -> ListItem<'static> {
    let relative = match date.signed_duration_since(today).num_days() {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        -1 => "Yesterday".to_owned(),
        _ => date.format("%A, %-d %B").to_string(),
    };
    ListItem::new(Line::from(Span::styled(
        format!(" {relative}"),
        heading_style(),
    )))
}

/// Builds the row of an event under the header of `date`. A multi-day event shows a marker on
/// the days after its start.
fn event_item(app: &App, event: &Event, date: NaiveDate) -> ListItem<'static> {
    let calendar = app.calendar(&event.calendar_id);
    let start = if event.all_day {
        "  All day  ".to_owned()
    } else if event.display_start_date_in(&app.clock.zone()) < date {
        "  ↳ cont.  ".to_owned()
    } else {
        format!(
            "  {:<9}",
            time_text(app, &event.start.with_timezone(&app.clock.zone()))
        )
    };
    ListItem::new(Line::from(vec![
        Span::styled(start, Style::default().fg(palette().muted)),
        Span::styled("● ", Style::default().fg(event_color(app, event))),
        Span::styled(event.display_title().to_owned(), emphasis_style()),
        Span::styled(
            format!(
                "  {}",
                calendar.map_or("Unknown", |calendar| calendar.title.as_str())
            ),
            Style::default().fg(palette().muted),
        ),
    ]))
}

#[cfg(test)]
mod tests;
