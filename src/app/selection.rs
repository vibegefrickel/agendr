//! The event selection: the visible events, the selected event and its moves.

use crate::{
    app::{AgendaAnchor, App, ClockZone, Modal, Zoom},
    model::Event,
};
use chrono::{Duration, NaiveDate};
use std::collections::HashSet;

/// The active date and the selected event by identity, while the view changes. An index into
/// the visible events does not survive another order or another visible range.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct SelectionContext {
    pub(super) active_date: NaiveDate,
    pub(super) selected_event_id: Option<String>,
}

impl App {
    /// Gives the events of enabled calendars in the visible range, sorted by start and end.
    /// `selected_event` is an index into this list.
    pub fn visible_events(&self) -> Vec<&Event> {
        self.events_at(&self.visible_event_indices())
    }

    /// Gives the `visible_events()` order as indices into the snapshot events, so that one
    /// frame can keep the list in `FrameView` without a borrow of the app.
    pub(crate) fn visible_event_indices(&self) -> Vec<usize> {
        #[cfg(test)]
        super::frame::count_work(super::frame::FrameWork::VisibleEvents);
        let (start, end) = self.view_range();
        let (visible_start_date, visible_end_date) = self.view_date_range();
        let enabled = self
            .snapshot
            .calendars
            .iter()
            .filter(|calendar| calendar.enabled)
            .map(|calendar| calendar.id.as_str())
            .collect::<HashSet<_>>();
        let mut events = self
            .snapshot
            .events
            .iter()
            .enumerate()
            .filter(|(_, event)| {
                let intersects = if event.all_day_date_range().is_some() {
                    event.all_day_intersects_dates(visible_start_date, visible_end_date)
                } else {
                    event.start < end && event.end > start
                };
                intersects && enabled.contains(event.calendar_id.as_str())
            })
            .collect::<Vec<_>>();
        events.sort_by_key(|(_, event)| (!event.all_day, event.start, event.end));
        events.into_iter().map(|(index, _)| index).collect()
    }

    /// Turns indices into the snapshot events back into the events, in the same order.
    pub(crate) fn events_at(&self, indices: &[usize]) -> Vec<&Event> {
        indices
            .iter()
            .filter_map(|index| self.snapshot.events.get(*index))
            .collect()
    }

    /// Gives the event that the keys act on: the search result in the search, else the
    /// selected visible event.
    pub fn selected_event_ref(&self) -> Option<&Event> {
        if matches!(self.modal(), Some(Modal::Search(_))) {
            return self.selected_event_in(&[]);
        }
        self.selected_event_in(&self.visible_events())
    }

    /// Gives the event that the keys act on, with the visible events of the caller. A frame
    /// passes its own list, so that the draw does not filter the events again.
    pub(crate) fn selected_event_in<'app>(
        &'app self,
        visible: &[&'app Event],
    ) -> Option<&'app Event> {
        match self.modal() {
            Some(Modal::Search(search)) => search
                .result_indices
                .get(search.selected)
                .and_then(|index| self.snapshot.events.get(*index)),
            _ => visible
                .get(self.selected_event)
                .copied()
                // A grid action targets an event of the active date, never a selection from
                // another cell.
                .filter(|event| {
                    !self.zoom_has_day_cells()
                        || event.occurs_on_in(&self.clock.zone(), self.active_date)
                }),
        }
    }

    /// Tells whether the zoom level draws one cell for each day instead of a list or a grid.
    pub(crate) fn zoom_has_day_cells(&self) -> bool {
        matches!(self.zoom, Zoom::Fortnight | Zoom::Month | Zoom::Year)
    }

    /// Gives the event of the open Details by its identity, not by the selected row. A refresh
    /// can reorder the rows, and a Month event can hide behind the overflow.
    pub fn details_event_ref(&self) -> Option<&Event> {
        let context = self.interaction_context.as_ref()?;
        self.visible_events()
            .into_iter()
            .find(|event| event.id == context.occurrence_id)
    }

    /// Records the active date and the selected event before the view changes.
    pub(super) fn selection_context(&self) -> SelectionContext {
        let selected = self.selected_event_ref();
        SelectionContext {
            active_date: self.active_date,
            selected_event_id: selected.map(|event| event.id.clone()),
        }
    }

    /// Selects a visible event by its identity. Gives `false` when the event is not visible.
    pub(super) fn select_visible_event_id(&mut self, id: &str) -> bool {
        let Some(index) = self
            .visible_events()
            .iter()
            .position(|event| event.id == id)
        else {
            return false;
        };
        self.selected_event = index;
        true
    }

    /// Selects no event. The index `usize::MAX` is out of range, so `selected_event_ref` gives
    /// `None` and never a neighbor, and no second selection state is necessary.
    pub(super) fn clear_event_selection(&mut self) {
        self.selected_event = usize::MAX;
    }

    /// Restores the active date and the selection after the view changed.
    pub(super) fn restore_selection_context(&mut self, context: SelectionContext) {
        // The active date and the selection are independent. A multi-day event can start weeks
        // before the active date, and its selection never moves the view back to that start.
        self.active_date = context.active_date;
        if let Some(id) = context.selected_event_id {
            if !self.select_visible_event_id(&id) {
                self.clear_event_selection();
            }
        } else {
            self.clear_event_selection();
        }
    }

    /// Moves the selection through the visible events. Without a selection, it starts at the
    /// end in the direction of the move.
    pub(super) fn move_selection(&mut self, delta: isize) {
        self.agenda_anchor = AgendaAnchor::Selection;
        let count = self.visible_events().len();
        if count == 0 {
            self.clear_event_selection();
        } else if self.selected_event >= count {
            self.selected_event = if delta < 0 { count - 1 } else { 0 };
        } else if delta < 0 {
            self.selected_event = self.selected_event.saturating_sub(delta.unsigned_abs());
        } else {
            self.selected_event = (self.selected_event + delta.unsigned_abs()).min(count - 1);
        }
    }

    /// Gives the events of one day cell in the order of the cell: multi-day, all-day, then timed.
    pub(crate) fn month_cell_events(&self, date: NaiveDate) -> Vec<&Event> {
        self.month_cell_events_by_day(date, 1)
            .pop()
            .unwrap_or_default()
    }

    /// Buckets the events of enabled calendars for `days` consecutive days from `first` in one
    /// pass. Bucket `n` is the day `first + n`, in the order of `month_cell_events`.
    pub(crate) fn month_cell_events_by_day(
        &self,
        first: NaiveDate,
        days: usize,
    ) -> Vec<Vec<&Event>> {
        self.month_cell_indices_by_day(first, days)
            .iter()
            .map(|indices| self.events_at(indices))
            .collect()
    }

    /// Gives the buckets of `month_cell_events_by_day` as indices into the snapshot events, so
    /// that one frame can keep them in `FrameView` without a borrow of the app.
    pub(crate) fn month_cell_indices_by_day(
        &self,
        first: NaiveDate,
        days: usize,
    ) -> Vec<Vec<usize>> {
        #[cfg(test)]
        super::frame::count_work(super::frame::FrameWork::MonthBuckets);
        let zone = self.clock.zone();
        let enabled = self
            .snapshot
            .calendars
            .iter()
            .filter(|calendar| calendar.enabled)
            .map(|calendar| calendar.id.as_str())
            .collect::<HashSet<_>>();
        let mut buckets = vec![Vec::new(); days];
        for (index, event) in self.snapshot.events.iter().enumerate() {
            if !enabled.contains(event.calendar_id.as_str()) {
                continue;
            }
            let (start, end) = event.date_span_in(&zone);
            let offset = |date: NaiveDate| (date - first).num_days();
            let from = usize::try_from(offset(start).max(0)).unwrap_or(0);
            let to = usize::try_from(offset(end) + 1).unwrap_or(0).min(days);
            for bucket in buckets.iter_mut().take(to).skip(from) {
                bucket.push((index, event));
            }
        }
        buckets
            .into_iter()
            .map(|mut events| {
                events.sort_by_cached_key(|(_, event)| {
                    let event: &Event = event;
                    (cell_event_kind(event, zone), event.start, event.id.as_str())
                });
                events.into_iter().map(|(index, _)| index).collect()
            })
            .collect()
    }

    /// Moves the selection through the events of the active date, in the order of the screen.
    /// With `wrap`, the move goes from the last event to the first one, as `Tab` does. Without
    /// it, the move stops at the first and the last event, as `j` and `k` do.
    pub(super) fn move_active_date_event_selection(&mut self, delta: isize, wrap: bool) {
        let indices = self.active_date_event_order();
        let Some(first) = indices.first().copied() else {
            self.clear_event_selection();
            self.set_notice("No events on the active date");
            return;
        };
        let current = indices
            .iter()
            .position(|index| *index == self.selected_event);
        let selected = match current {
            Some(current) => {
                let count = isize::try_from(indices.len()).unwrap_or(isize::MAX);
                let current = isize::try_from(current).unwrap_or(isize::MAX);
                let next = current.saturating_add(delta);
                let next = if wrap {
                    next.rem_euclid(count)
                } else {
                    next.clamp(0, count - 1)
                };
                indices[usize::try_from(next).unwrap_or_default()]
            }
            None if delta < 0 => *indices.last().unwrap_or(&first),
            None => first,
        };
        self.selected_event = selected;
    }

    /// Gives the events of the active date in the order of the screen, as indices into
    /// `visible_events()`. A time grid draws the all-day lanes and then the timed events in the
    /// order of `visible_events()`. The Fortnight is a time grid, so it uses this order too. A day
    /// cell of the Month has its own order.
    fn active_date_event_order(&self) -> Vec<usize> {
        let visible = self.visible_events();
        if matches!(self.zoom, Zoom::Days(_) | Zoom::Fortnight) {
            let zone = self.clock.zone();
            return visible
                .iter()
                .enumerate()
                .filter(|(_, event)| event.occurs_on_in(&zone, self.active_date))
                .map(|(index, _)| index)
                .collect();
        }
        // The selection stays an index into `visible_events()`, so this code skips a cell event
        // outside the visible range.
        self.month_cell_events(self.active_date)
            .into_iter()
            .filter_map(|event| {
                visible
                    .iter()
                    .position(|candidate| std::ptr::eq(*candidate, event))
            })
            .collect()
    }

    /// Clears a selection that points past the visible events.
    pub(super) fn clamp_selection(&mut self) {
        if self.selected_event < self.visible_events().len() {
            return;
        }
        self.clear_event_selection();
    }

    /// Clears the selection when Today owns the Agenda and the selected row is below the
    /// viewport.
    pub(crate) fn reanchor_agenda_selection(&mut self, selected_row: Option<usize>, rows: u16) {
        if self.agenda_anchor == AgendaAnchor::Today
            && selected_row.is_some_and(|row| row >= usize::from(rows))
        {
            self.clear_event_selection();
        }
    }
}

/// Ranks an event for a day cell: 0 for multi-day, 1 for all-day, 2 for timed.
fn cell_event_kind(event: &Event, zone: ClockZone) -> u8 {
    let multi_day = event
        .all_day_date_range()
        .is_some_and(|(start, end)| end > start + Duration::days(1))
        || (!event.all_day
            && event.start.with_timezone(&zone).date_naive()
                != event.end.with_timezone(&zone).date_naive());
    match (multi_day, event.all_day) {
        (true, _) => 0,
        (false, true) => 1,
        (false, false) => 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::Clock,
        backend::{CalendarBackend, MockBackend},
        config::Config,
        model::Snapshot,
    };
    use chrono::TimeZone;

    fn event(id: &str, calendar: &str, start: &str, end: &str, dates: Option<[&str; 2]>) -> Event {
        serde_json::from_value(serde_json::json!({
            "id": id,
            "calendarId": calendar,
            "title": id,
            "start": start,
            "end": end,
            "allDay": dates.is_some(),
            "allDayStartDate": dates.map(|pair| pair[0]),
            "allDayEndDateExclusive": dates.map(|pair| pair[1]),
        }))
        .unwrap()
    }

    async fn app_with_events() -> App {
        let mut calendars = MockBackend::seeded().calendars().await.unwrap();
        calendars[0].id = "work".into();
        calendars[0].enabled = true;
        calendars[1].id = "off".into();
        calendars[1].enabled = false;
        let events = vec![
            event(
                "timed-b",
                "work",
                "2026-01-14T10:00:00Z",
                "2026-01-14T11:00:00Z",
                None,
            ),
            event(
                "timed-a",
                "work",
                "2026-01-14T10:00:00Z",
                "2026-01-14T11:00:00Z",
                None,
            ),
            event(
                "timed-c",
                "work",
                "2026-01-14T09:00:00Z",
                "2026-01-14T09:30:00Z",
                None,
            ),
            event(
                "all-day",
                "work",
                "2026-01-14T00:00:00Z",
                "2026-01-15T00:00:00Z",
                Some(["2026-01-14", "2026-01-15"]),
            ),
            event(
                "multi-all-day",
                "work",
                "2026-01-13T00:00:00Z",
                "2026-01-16T00:00:00Z",
                Some(["2026-01-13", "2026-01-16"]),
            ),
            event(
                "multi-timed",
                "work",
                "2026-01-13T20:00:00Z",
                "2026-01-14T09:00:00Z",
                None,
            ),
            event(
                "hidden",
                "off",
                "2026-01-14T10:00:00Z",
                "2026-01-14T11:00:00Z",
                None,
            ),
            event(
                "later",
                "work",
                "2026-01-20T10:00:00Z",
                "2026-01-20T11:00:00Z",
                None,
            ),
        ];
        let instant = chrono_tz::Europe::Berlin
            .with_ymd_and_hms(2026, 1, 14, 10, 0, 0)
            .unwrap();
        App::with_clock(
            Config::default(),
            Snapshot {
                calendars,
                events,
                ..Snapshot::default()
            },
            Clock::Fixed(instant),
        )
    }

    fn ids(events: &[&Event]) -> Vec<String> {
        events.iter().map(|event| event.id.clone()).collect()
    }

    #[tokio::test]
    async fn a_day_cell_lists_multi_day_then_all_day_then_timed_events_of_enabled_calendars() {
        let app = app_with_events().await;
        let date = NaiveDate::from_ymd_opt(2026, 1, 14).unwrap();
        assert_eq!(
            ids(&app.month_cell_events(date)),
            [
                "multi-all-day",
                "multi-timed",
                "all-day",
                "timed-c",
                "timed-a",
                "timed-b"
            ]
        );
    }

    #[tokio::test]
    async fn day_buckets_hold_each_event_on_each_of_its_days_only() {
        let app = app_with_events().await;
        let first = NaiveDate::from_ymd_opt(2026, 1, 12).unwrap();
        let buckets = app.month_cell_events_by_day(first, 5);
        let counts = buckets.iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(counts, [0, 2, 6, 1, 0]);
        assert_eq!(ids(&buckets[1]), ["multi-all-day", "multi-timed"]);
        assert_eq!(ids(&buckets[3]), ["multi-all-day"]);
    }

    #[test]
    fn a_selection_move_without_visible_events_clears_the_selection() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.selected_event = 3;
        app.move_selection(1);
        assert_eq!(app.selected_event, usize::MAX);
        assert_eq!(app.agenda_anchor, AgendaAnchor::Selection);
    }

    #[test]
    fn a_tab_without_events_on_the_active_date_clears_the_selection_and_says_so() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.selected_event = 3;
        app.move_active_date_event_selection(1, true);
        assert_eq!(app.selected_event, usize::MAX);
        assert_eq!(
            app.status().map(|status| status.text.as_str()),
            Some("No events on the active date")
        );
    }
}
