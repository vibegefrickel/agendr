//! The rows of the agenda list: a date header for each day, then the events of that day.

use crate::{
    app::App,
    model::{Event, local_time},
};
use jiff::{civil::Date, tz::TimeZone};

/// The lines of the header item: the date, the rule under it and a blank line.
pub(crate) const HEADER_ROWS: usize = 3;

/// Gives one row for each local date that an event overlaps. The row keeps the index of the
/// occurrence for the selection. The loop steps by calendar date, because a local day can be 23
/// or 25 hours long.
pub(crate) fn agenda_event_rows(
    zone: &TimeZone,
    events: &[&Event],
    first_date: Date,
    end_date: Date,
) -> Vec<(Date, usize)> {
    let mut rows = Vec::new();
    let mut date = first_date;
    while date < end_date {
        // The loop condition guarantees a successor. The `break` never runs.
        let Ok(next) = date.tomorrow() else {
            break;
        };
        let boundaries = local_time::start_of_day(zone, date)
            .zip(local_time::start_of_day(zone, next))
            .map(|(start, end)| (start.timestamp(), end.timestamp()));
        for (index, event) in events.iter().enumerate() {
            let overlaps = if event.all_day_date_range().is_some() {
                event.all_day_intersects_dates(date, next)
            } else {
                // A zero-length event at the day start belongs to that day.
                boundaries.is_some_and(|(start, end)| {
                    event.start < end && (event.end > start || event.start >= start)
                })
            };
            if overlaps {
                rows.push((date, index));
            }
        }
        date = next;
    }
    rows
}

/// One row of the agenda list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum AgendaRow {
    /// The header of a day.
    Date(Date),
    /// One occurrence of an event on a day, as an index into `visible_events()`.
    Event { date: Date, event_index: usize },
}

/// The agenda list rows, shared by the drawing and the Today reanchoring.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AgendaRows {
    /// The rows from top to bottom.
    pub(crate) rows: Vec<AgendaRow>,
    /// For each visible event, the row of its first occurrence.
    first_rows: Vec<Option<usize>>,
}

impl AgendaRows {
    /// Lists the agenda rows of the active date. The all-day events come first, then the timed
    /// events in the order of `events`.
    pub(crate) fn new(app: &App, events: &[&Event]) -> Self {
        let end_date = app.active_date.tomorrow().unwrap_or(app.active_date);
        let mut rows = Vec::new();
        let mut first_rows = vec![None; events.len()];
        let mut previous_date = None;
        let mut occurrences =
            agenda_event_rows(&app.clock.zone(), events, app.active_date, end_date);
        // The sort is stable, so the timed events keep their order by start.
        occurrences.sort_by_key(|&(date, event_index)| (date, !events[event_index].all_day));
        for (date, event_index) in occurrences {
            if previous_date != Some(date) {
                rows.push(AgendaRow::Date(date));
                previous_date = Some(date);
            }
            first_rows[event_index].get_or_insert(rows.len());
            rows.push(AgendaRow::Event { date, event_index });
        }
        Self { rows, first_rows }
    }

    /// If the agenda lists an event, gives the row of its first occurrence.
    pub(crate) fn first_row_of(&self, event_index: usize) -> Option<usize> {
        self.first_rows.get(event_index).copied().flatten()
    }

    /// Gives the screen line of the first occurrence of an event. A header item is
    /// `HEADER_ROWS` lines tall, so the row index alone is not the line.
    pub(crate) fn first_line_of(&self, event_index: usize) -> Option<usize> {
        let row = self.first_row_of(event_index)?;
        let headers = self.rows[..row]
            .iter()
            .filter(|row| matches!(row, AgendaRow::Date(_)))
            .count();
        Some(row + headers * (HEADER_ROWS - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Zoom,
        ui::test_support::{dense_day_app, fixture_local_time},
    };
    use jiff::ToSpan as _;

    #[tokio::test]
    async fn agenda_overlap_rows_use_exclusive_midnight_and_dst_calendar_dates() {
        let app = dense_day_app(1, false).await;
        for (first, last) in [("2026-03-28", "2026-03-30"), ("2026-10-24", "2026-10-26")] {
            let date = Date::strptime("%Y-%m-%d", first).unwrap();
            let end = Date::strptime("%Y-%m-%d", last).unwrap();
            let mut event = app.snapshot.events[0].clone();
            event.start = fixture_local_time(date, "23:00");
            event.end = fixture_local_time(end, "00:00");
            let rows =
                agenda_event_rows(&app.clock.zone(), &[&event], date, end.tomorrow().unwrap());
            assert_eq!(rows, vec![(date, 0), (date.tomorrow().unwrap(), 0)]);
            event.all_day = true;
            event.all_day_start_date = Some(date);
            event.all_day_end_date_exclusive = Some(end);
            assert_eq!(
                agenda_event_rows(&app.clock.zone(), &[&event], date, end.tomorrow().unwrap()),
                rows
            );
        }
    }

    #[tokio::test]
    async fn a_day_that_starts_in_a_dst_gap_keeps_its_timed_events() {
        let app = dense_day_app(1, false).await;
        let zone = crate::test_time::santiago();
        // Chile starts DST on 2026-09-06: 00:00 does not exist. The day before fails too,
        // because its end boundary is that missing midnight.
        for day in [(2026, 9, 5), (2026, 9, 6)] {
            let date = Date::new(day.0, day.1, day.2).unwrap();
            let noon = local_time::resolve(&zone, date.at(12, 0, 0, 0))
                .single()
                .unwrap()
                .timestamp();
            let mut event = app.snapshot.events[0].clone();
            event.start = noon;
            event.end = noon + jiff::SignedDuration::from_hours(1);
            let rows = agenda_event_rows(&zone, &[&event], date, date.tomorrow().unwrap());
            assert_eq!(rows, vec![(date, 0)], "{date}");
        }
    }

    #[tokio::test]
    async fn the_one_day_agenda_lists_an_event_that_spans_into_the_active_date() {
        let mut app = dense_day_app(2, false).await;
        app.zoom = Zoom::Agenda;
        let date = app.active_date;
        app.snapshot.events[0].start = fixture_local_time(date - 1.day(), "09:00");
        app.snapshot.events[0].end = fixture_local_time(date, "10:00");
        app.snapshot.events[1].start = fixture_local_time(date, "08:00");
        app.snapshot.events[1].end = fixture_local_time(date, "08:30");
        let events = app.visible_events();
        let agenda = AgendaRows::new(&app, &events);
        assert_eq!(
            agenda.rows,
            [
                AgendaRow::Date(date),
                AgendaRow::Event {
                    date,
                    event_index: 0
                },
                AgendaRow::Event {
                    date,
                    event_index: 1
                },
            ]
        );
        assert_eq!(agenda.first_row_of(0), Some(1));
        assert_eq!(agenda.first_row_of(1), Some(2));
        assert_eq!(agenda.first_row_of(2), None);
        assert_eq!(agenda.first_row_of(usize::MAX), None);
    }

    #[tokio::test]
    async fn the_agenda_lists_all_day_events_before_timed_events() {
        let mut app = dense_day_app(3, false).await;
        app.zoom = Zoom::Agenda;
        let date = app.active_date;
        app.snapshot.events[0].start = fixture_local_time(date - 1.day(), "22:00");
        app.snapshot.events[0].end = fixture_local_time(date, "01:00");
        app.snapshot.events[1].start = fixture_local_time(date, "08:00");
        app.snapshot.events[1].end = fixture_local_time(date, "09:00");
        let all_day = &mut app.snapshot.events[2];
        all_day.all_day = true;
        all_day.all_day_start_date = Some(date);
        all_day.all_day_end_date_exclusive = date.tomorrow().ok();
        all_day.start = fixture_local_time(date, "00:00");
        all_day.end = fixture_local_time(date.tomorrow().unwrap(), "00:00");
        let events = app.visible_events();
        let order = AgendaRows::new(&app, &events)
            .rows
            .iter()
            .filter_map(|row| match row {
                AgendaRow::Event { event_index, .. } => Some(events[*event_index].id.clone()),
                AgendaRow::Date(_) => None,
            })
            .collect::<Vec<_>>();
        let expected = [2, 0, 1].map(|index| app.snapshot.events[index].id.clone());
        assert_eq!(order, expected);
    }
}
