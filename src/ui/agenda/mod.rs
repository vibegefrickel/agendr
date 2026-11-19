use super::calendar_colors::CalendarColors;
use super::text::{content_block, display_width, time_text, truncate_display_width};
use super::theme::{emphasis_style, palette, selection_style, today_style};
use crate::{
    app::{AgendaAnchor, App},
    layout::{AgendaRow, AgendaRows},
    model::Event,
};
use jiff::{
    SignedDuration,
    civil::{Date, Time},
    tz::TimeZone,
};
use std::borrow::Cow;

use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::{Color, Style},
    text::{Line, Span},
    widgets::{HighlightSpacing, List, ListItem, ListState, Paragraph},
};

/// The widest the agenda list can be. A longer line is hard to read.
const MAX_LIST_WIDTH: u16 = 80;
/// The columns that the detail (the place or the notes) needs at least.
const MIN_DETAIL_WIDTH: usize = 6;
/// The columns between the title column and the detail column.
const COLUMN_GAP: usize = 2;
/// The rows of the header item: the date, the rule under it and a blank row.
const HEADER_ROWS: usize = 3;

/// The widths of the columns of the event rows. Every row uses the same widths, so that the
/// titles and the details line up like a table without borders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AgendaColumns {
    /// The time range column. The widest range is two 12 hour times.
    range: usize,
    /// The title column: as wide as the widest title, within the room of the list.
    title: usize,
    /// The detail column after the gap. If no row has a detail, the width is zero.
    detail: usize,
}

/// Draws the agenda list of the selected day in the middle of the content area. The log lines use
/// `trace`, because they hold event titles and come with each frame.
pub(super) fn draw_agenda(frame: &mut Frame<'_>, app: &App, events: &[&Event], area: Rect) {
    let inner = content_block().inner(area);
    let agenda = AgendaRows::new(app, events);
    let today = app.clock.today();
    if events.is_empty() {
        draw_no_events(frame, inner, app.active_date, today);
        return;
    }
    let list_area = agenda_list_area(inner, agenda.rows.len() + HEADER_ROWS - 1);
    let zone = app.clock.zone();
    let columns = agenda_columns(app, events, &agenda.rows, list_area.width);
    let colors = CalendarColors::new(&app.snapshot.calendars);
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
                event_item(app, event, date, &zone, columns, colors.of_event(event))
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
    // The symbol column is always there, so that the rows do not move with the selection.
    let list = List::new(items)
        .highlight_style(selection_style())
        .highlight_symbol("▶")
        .highlight_spacing(HighlightSpacing::Always);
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
    middle_of(inner, inner.width.min(MAX_LIST_WIDTH), height)
}

/// Gives a rect of `width` by `height` in the middle of `area`, cut to `area`. The odd cell goes
/// below and to the right, unlike `Rect::centered`, so that the list keeps its rows.
fn middle_of(area: Rect, width: u16, height: u16) -> Rect {
    Rect::new(
        area.x + area.width.saturating_sub(width) / 2,
        area.y + area.height.saturating_sub(height) / 2,
        width.min(area.width),
        height.min(area.height),
    )
}

/// Shows that the day has no events, with its date, in the middle of the area.
fn draw_no_events(frame: &mut Frame<'_>, inner: Rect, date: Date, today: Date) {
    if inner.height < 2 || inner.width == 0 {
        return;
    }
    let muted = Style::default().fg(palette().muted);
    let lines = vec![
        Line::from(Span::styled("No events", muted)),
        Line::from(day_label(date, today, muted)),
    ];
    frame.render_widget(
        Paragraph::new(lines).alignment(Alignment::Center),
        middle_of(inner, inner.width, 2),
    );
}

/// The block before the date of today. It looks like the mode block of the status bar.
const TODAY_BLOCK: &str = " TODAY ";

/// Names a day with its weekday and date in `style`. Today gets the `TODAY` block before it, and
/// tomorrow gets its relative name.
fn day_label(date: Date, today: Date, style: Style) -> Vec<Span<'static>> {
    let full = date.strftime("%A, %B %-d").to_string();
    match i64::from((date - today).get_days()) {
        0 => vec![
            Span::styled(TODAY_BLOCK, today_style()),
            Span::styled(format!(" {full}"), style),
        ],
        1 => vec![Span::styled(format!("Tomorrow, {full}"), style)],
        _ => vec![Span::styled(full, style)],
    }
}

/// Builds the header of the day: the date in the middle, a rule as long as the date under it,
/// and a blank row before the events.
fn date_header_item(date: Date, today: Date) -> ListItem<'static> {
    let label = day_label(date, today, emphasis_style());
    let width = label.iter().map(|span| display_width(&span.content)).sum();
    let rule = "─".repeat(width);
    ListItem::new(vec![
        Line::from(label).centered(),
        Line::from(Span::styled(rule, Style::default().fg(palette().muted))).centered(),
        Line::from(""),
    ])
}

/// Gives the detail of an event for its row: the place, or else the first line of the notes.
/// The row has one line, so the lines of an address join with a comma.
fn event_detail(event: &Event) -> Option<Cow<'_, str>> {
    let location = event.location_lines().collect::<Vec<_>>();
    match location.as_slice() {
        [] => event
            .notes
            .lines()
            .find(|line| !line.trim().is_empty())
            .map(Cow::Borrowed),
        [line] => Some(Cow::Borrowed(line)),
        lines => Some(Cow::Owned(lines.join(", "))),
    }
}

/// Measures the columns of the event rows. The title column takes the widest title, and the
/// detail column gets the rest. When the room is short, the detail keeps its minimum and the
/// titles truncate.
fn agenda_columns(app: &App, events: &[&Event], rows: &[AgendaRow], width: u16) -> AgendaColumns {
    let range = if app.config.time_format.eq_ignore_ascii_case("12h") {
        17
    } else {
        11
    };
    // The highlight symbol, the padded range and the bullet come before the title.
    let used = 1 + 2 + range + 2 + 2;
    let available = usize::from(width).saturating_sub(used);
    let (widest_title, any_detail) = rows
        .iter()
        .filter_map(|row| match row {
            AgendaRow::Event { event_index, .. } => Some(events[*event_index]),
            AgendaRow::Date(_) => None,
        })
        .fold((0, false), |(widest, any_detail), event| {
            (
                widest.max(display_width(event.display_title())),
                any_detail || event_detail(event).is_some(),
            )
        });
    if !any_detail || available < MIN_DETAIL_WIDTH + COLUMN_GAP + 1 {
        return AgendaColumns {
            range,
            title: widest_title.min(available),
            detail: 0,
        };
    }
    let title = widest_title.min(available - MIN_DETAIL_WIDTH - COLUMN_GAP);
    AgendaColumns {
        range,
        title,
        detail: available - title - COLUMN_GAP,
    }
}

/// Gives the time range of a timed event on `date`. An arrow replaces a bound that lies outside
/// of the day.
fn time_range_text(app: &App, event: &Event, date: Date, zone: &TimeZone) -> String {
    let start = if event.display_start_date_in(zone) < date {
        "↑".to_owned()
    } else {
        time_text(app, &event.start.to_zoned_datetime(zone.clone()))
    };
    let end = if ends_after(event, date, zone) {
        "↓".to_owned()
    } else {
        time_text(app, &event.end.to_zoned_datetime(zone.clone()))
    };
    format!("{start}–{end}")
}

/// Tells whether an event ends after the day. An end at midnight belongs to the day before.
fn ends_after(event: &Event, date: Date, zone: &TimeZone) -> bool {
    let end = event.end.to_zoned_datetime(zone.clone());
    let last_moment = if end.time() == Time::midnight() {
        end - SignedDuration::from_nanos(1)
    } else {
        end
    };
    last_moment.date() > date
}

/// Builds the row of an event on `date`: the time range, the bullet, the title in its column
/// and the detail in its column.
fn event_item(
    app: &App,
    event: &Event,
    date: Date,
    zone: &TimeZone,
    columns: AgendaColumns,
    color: Color,
) -> ListItem<'static> {
    let muted = Style::default().fg(palette().muted);
    let range = if event.all_day {
        String::new()
    } else {
        time_range_text(app, event, date, zone)
    };
    let range = format!("  {range:<width$}  ", width = columns.range);
    let title = truncate_display_width(event.display_title(), columns.title);
    let detail = event_detail(event)
        .filter(|_| columns.detail > 0)
        .map(|detail| {
            let padding = columns.title.saturating_sub(display_width(&title)) + COLUMN_GAP;
            format!(
                "{:padding$}{}",
                "",
                truncate_display_width(&detail, columns.detail)
            )
        });
    let mut spans = vec![
        Span::styled(range, muted),
        Span::styled("● ", Style::default().fg(color)),
        Span::styled(title, emphasis_style()),
    ];
    spans.extend(detail.map(|text| Span::styled(text, muted)));
    ListItem::new(Line::from(spans))
}

#[cfg(test)]
mod tests;
