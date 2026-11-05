use super::text::{
    centered_fixed, content_block, display_width, time_text, truncate_display_width,
};
use super::theme::{emphasis_style, event_color, palette, selection_style};
use crate::{
    app::{AgendaAnchor, App, ClockZone},
    layout::{AgendaRow, AgendaRows},
    model::Event,
};
use chrono::{Duration, NaiveDate, NaiveTime};

use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::Style,
    text::{Line, Span},
    widgets::{List, ListItem, ListState, Paragraph},
};

/// The widest the agenda list can be. A longer line is hard to read.
const MAX_LIST_WIDTH: u16 = 80;
/// The columns that the location needs at least, with its separator.
const MIN_LOCATION_WIDTH: usize = 6;

/// Draws the agenda list of the selected day in the middle of the content area. The log lines use
/// `trace`, because they hold event titles and come with each frame.
pub(super) fn draw_agenda(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let inner = content_block().inner(area);
    let events = app.visible_events();
    let agenda = AgendaRows::new(app, &events);
    let today = app.clock.today();
    if events.is_empty() {
        draw_no_events(frame, inner, app.active_date, today);
        return;
    }
    let list_area = agenda_list_area(inner, agenda.rows.len());
    let zone = app.clock.zone();
    let items = agenda
        .rows
        .iter()
        .map(|row| match *row {
            AgendaRow::Date(date) => date_header_item(date, today),
            AgendaRow::Event { date, event_index } => {
                let event = events[event_index];
                tracing::trace!(
                    %date,
                    event_index,
                    event_id = ?event.id,
                    title = ?event.title,
                    selected = event_index == app.selected_event,
                    "agenda event row"
                );
                event_item(app, event, date, zone, list_area.width)
            }
        })
        .collect::<Vec<_>>();
    let viewport_rows = list_area.height;
    tracing::trace!(
        input_events = events.len(),
        rendered_rows = items.len(),
        viewport_rows,
        "agenda render"
    );
    let list = List::new(items)
        .highlight_style(selection_style())
        .highlight_symbol("▶");
    let selected_list_index = agenda.first_row_of(app.selected_event).filter(|row| {
        app.agenda_anchor != AgendaAnchor::Today || *row < usize::from(viewport_rows)
    });
    let mut state = ListState::default().with_selected(selected_list_index);
    frame.render_stateful_widget(list, list_area, &mut state);
    tracing::trace!(offset_after = state.offset(), "agenda state");
}

/// Gives the block of the list. It is centered, at most `MAX_LIST_WIDTH` wide and as tall as its
/// rows. If the rows do not fit, the block takes the full height and the list scrolls.
fn agenda_list_area(inner: Rect, row_count: usize) -> Rect {
    let height = u16::try_from(row_count)
        .unwrap_or(u16::MAX)
        .min(inner.height);
    centered_fixed(inner, inner.width.min(MAX_LIST_WIDTH), height)
}

/// Shows that the day has no events, with its date, in the middle of the area.
fn draw_no_events(frame: &mut Frame<'_>, inner: Rect, date: NaiveDate, today: NaiveDate) {
    if inner.height < 2 || inner.width == 0 {
        return;
    }
    let muted = Style::default().fg(palette().muted);
    let lines = vec![
        Line::from(Span::styled("No events", muted)),
        Line::from(Span::styled(day_label(date, today), muted)),
    ];
    frame.render_widget(
        Paragraph::new(lines).alignment(Alignment::Center),
        centered_fixed(inner, inner.width, 2),
    );
}

/// Names a day with its weekday and date. Today and tomorrow get a relative name before it.
fn day_label(date: NaiveDate, today: NaiveDate) -> String {
    let full = date.format("%A, %B %-d").to_string();
    match date.signed_duration_since(today).num_days() {
        0 => format!("Today, {full}"),
        1 => format!("Tomorrow, {full}"),
        _ => full,
    }
}

/// Builds the header of the day.
fn date_header_item(date: NaiveDate, today: NaiveDate) -> ListItem<'static> {
    ListItem::new(Line::from(Span::styled(
        format!("   {}", day_label(date, today)),
        emphasis_style(),
    )))
}

/// Gives the time range of a timed event on `date`. An arrow replaces a bound that lies outside
/// of the day.
fn time_range_text(app: &App, event: &Event, date: NaiveDate, zone: ClockZone) -> String {
    let start = if event.display_start_date_in(&zone) < date {
        "↑".to_owned()
    } else {
        time_text(app, &event.start.with_timezone(&zone))
    };
    let end = if ends_after(event, date, zone) {
        "↓".to_owned()
    } else {
        time_text(app, &event.end.with_timezone(&zone))
    };
    format!("{start}–{end}")
}

/// Tells if an event ends after the day. An end at midnight belongs to the day before.
fn ends_after(event: &Event, date: NaiveDate, zone: ClockZone) -> bool {
    let end = event.end.with_timezone(&zone);
    let last_moment = if end.time() == NaiveTime::MIN {
        end - Duration::nanoseconds(1)
    } else {
        end
    };
    last_moment.date_naive() > date
}

/// Builds the row of an event on `date`: the bullet, the time range, the title and the location.
fn event_item(
    app: &App,
    event: &Event,
    date: NaiveDate,
    zone: ClockZone,
    width: u16,
) -> ListItem<'static> {
    let muted = Style::default().fg(palette().muted);
    // The widest range is two 12 hour times, so that the bullets line up.
    let range_width = if app.config.time_format.eq_ignore_ascii_case("12h") {
        17
    } else {
        11
    };
    let range = if event.all_day {
        String::new()
    } else {
        time_range_text(app, event, date, zone)
    };
    let range = format!("  {range:<range_width$}  ");
    // The highlight symbol, the bullet and the range come before the title.
    let used = 1 + 2 + display_width(&range);
    let available = usize::from(width).saturating_sub(used);
    let title = truncate_display_width(event.display_title(), available);
    let room = available.saturating_sub(display_width(&title));
    let location = (!event.location.is_empty() && room >= MIN_LOCATION_WIDTH)
        .then(|| format!("  {}", truncate_display_width(&event.location, room - 2)));
    let mut spans = vec![
        Span::styled(range, muted),
        Span::styled("● ", Style::default().fg(event_color(app, event))),
        Span::styled(title, emphasis_style()),
    ];
    spans.extend(location.map(|text| Span::styled(text, muted)));
    ListItem::new(Line::from(spans))
}

#[cfg(test)]
mod tests;
