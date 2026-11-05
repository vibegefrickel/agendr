//! The rows of the agenda list: a date header for each day, then the events of that day.

use crate::{
    app::{App, ClockZone},
    model::Event,
};
use chrono::{NaiveDate, NaiveTime, TimeZone};

/// Gives one row for each local date that an event overlaps. The row keeps the index of the
/// occurrence for the selection. The loop steps by calendar date, because a local day can be 23
/// or 25 hours long.
pub(crate) fn agenda_event_rows(
    zone: ClockZone,
    events: &[&Event],
    first_date: NaiveDate,
    end_date: NaiveDate,
) -> Vec<(NaiveDate, usize)> {
    let mut rows = Vec::new();
    let mut date = first_date;
    while date < end_date {
        // The loop condition guarantees a successor. The `break` never runs.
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
    /// Lists the agenda rows of the active date. The all-day events come first, then the timed
    /// events in the order of `events`.
    pub(crate) fn new(app: &App, events: &[&Event]) -> Self {
        let end_date = app.active_date.succ_opt().unwrap_or(app.active_date);
        let mut rows = Vec::new();
        let mut first_rows = vec![None; events.len()];
        let mut previous_date = None;
        let mut occurrences =
            agenda_event_rows(app.clock.zone(), events, app.active_date, end_date);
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

    /// Gives the row of the first occurrence of an event, if the agenda lists it.
    pub(crate) fn first_row_of(&self, event_index: usize) -> Option<usize> {
        self.first_rows.get(event_index).copied().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Zoom,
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
    async fn the_one_day_agenda_lists_an_event_that_spans_into_the_active_date() {
        let mut app = dense_day_app(2, false).await;
        app.zoom = Zoom::Agenda;
        let date = app.active_date;
        app.snapshot.events[0].start = fixture_local_time(date - Duration::days(1), "09:00");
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
        app.snapshot.events[0].start = fixture_local_time(date - Duration::days(1), "22:00");
        app.snapshot.events[0].end = fixture_local_time(date, "01:00");
        app.snapshot.events[1].start = fixture_local_time(date, "08:00");
        app.snapshot.events[1].end = fixture_local_time(date, "09:00");
        let all_day = &mut app.snapshot.events[2];
        all_day.all_day = true;
        all_day.all_day_start_date = Some(date);
        all_day.all_day_end_date_exclusive = date.succ_opt();
        all_day.start = fixture_local_time(date, "00:00");
        all_day.end = fixture_local_time(date.succ_opt().unwrap(), "00:00");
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
