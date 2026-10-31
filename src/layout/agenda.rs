//! The rows of the agenda list: a date header for each day, then the events of that day.

use crate::{
    app::{App, ClockZone},
    model::Event,
};
use chrono::{NaiveDate, NaiveTime, TimeZone};

/// Each overlapping local date gets a presentation row, retaining the index
/// of the original concrete occurrence for selection and actions. Dates are
/// advanced as calendar dates; local midnights may be 23 or 25 hours apart.
pub(crate) fn agenda_event_rows(
    zone: ClockZone,
    events: &[&Event],
    first_date: NaiveDate,
    end_date: NaiveDate,
) -> Vec<(NaiveDate, usize)> {
    let mut rows = Vec::new();
    let mut date = first_date;
    while date < end_date {
        // `date < end_date` guarantees a successor, so the `break` is unreachable.
        let Some(next) = date.succ_opt() else {
            break;
        };
        let boundaries = zone
            .from_local_datetime(&date.and_time(NaiveTime::MIN))
            .earliest()
            .zip(
                zone.from_local_datetime(&next.and_time(NaiveTime::MIN))
                    .earliest(),
            );
        for (index, event) in events.iter().enumerate() {
            let overlaps = if event.all_day_date_range().is_some() {
                event.all_day_intersects_dates(date, next)
            } else {
                boundaries.is_some_and(|(start, end)| event.start < end && event.end > start)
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
    Date(NaiveDate),
    /// One occurrence of an event on a day, as an index into `visible_events()`.
    Event { date: NaiveDate, event_index: usize },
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
    /// Lists the agenda rows from the active date to the end of the agenda range.
    pub(crate) fn new(app: &App, events: &[&Event]) -> Self {
        let end_date = app
            .view_range()
            .1
            .with_timezone(&app.clock.zone())
            .date_naive();
        let mut rows = Vec::new();
        let mut first_rows = vec![None; events.len()];
        let mut previous_date = None;
        for (date, event_index) in
            agenda_event_rows(app.clock.zone(), events, app.active_date, end_date)
        {
            if previous_date != Some(date) {
                rows.push(AgendaRow::Date(date));
                previous_date = Some(date);
            }
            first_rows[event_index].get_or_insert(rows.len());
            rows.push(AgendaRow::Event { date, event_index });
        }
        Self { rows, first_rows }
    }

    /// Gives the row of the first occurrence of an event, if the agenda lists it.
    pub(crate) fn first_row_of(&self, event_index: usize) -> Option<usize> {
        self.first_rows.get(event_index).copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::View,
        ui::test_support::{dense_day_app, fixture_local_time},
    };
    use chrono::Duration;

    #[tokio::test]
    async fn agenda_overlap_rows_use_exclusive_midnight_and_dst_calendar_dates() {
        let app = dense_day_app(1, false).await;
        for (first, last) in [("2026-03-28", "2026-03-30"), ("2026-10-24", "2026-10-26")] {
            let date = NaiveDate::parse_from_str(first, "%Y-%m-%d").unwrap();
            let end = NaiveDate::parse_from_str(last, "%Y-%m-%d").unwrap();
            let mut event = app.snapshot.events[0].clone();
            event.start = fixture_local_time(date, "23:00");
            event.end = fixture_local_time(end, "00:00");
            let rows =
                agenda_event_rows(app.clock.zone(), &[&event], date, end.succ_opt().unwrap());
            assert_eq!(rows, vec![(date, 0), (date.succ_opt().unwrap(), 0)]);
            event.all_day = true;
            event.all_day_start_date = Some(date);
            event.all_day_end_date_exclusive = Some(end);
            assert_eq!(
                agenda_event_rows(app.clock.zone(), &[&event], date, end.succ_opt().unwrap()),
                rows
            );
        }
    }

    #[tokio::test]
    async fn the_first_row_of_a_spanning_event_is_its_first_day() {
        let mut app = dense_day_app(2, false).await;
        app.view = View::Agenda;
        let date = app.active_date;
        app.snapshot.events[0].start = fixture_local_time(date, "09:00");
        app.snapshot.events[0].end = fixture_local_time(date + Duration::days(1), "10:00");
        app.snapshot.events[1].start = fixture_local_time(date + Duration::days(1), "08:00");
        app.snapshot.events[1].end = fixture_local_time(date + Duration::days(1), "08:30");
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
                AgendaRow::Date(date + Duration::days(1)),
                AgendaRow::Event {
                    date: date + Duration::days(1),
                    event_index: 0
                },
                AgendaRow::Event {
                    date: date + Duration::days(1),
                    event_index: 1
                },
            ]
        );
        assert_eq!(agenda.first_row_of(0), Some(1));
        assert_eq!(agenda.first_row_of(1), Some(4));
        assert_eq!(agenda.first_row_of(2), None);
        assert_eq!(agenda.first_row_of(usize::MAX), None);
    }
}
