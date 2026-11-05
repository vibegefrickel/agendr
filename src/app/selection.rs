//! The event selection: the visible events, the selected event and its moves.

use crate::{
    app::{AgendaAnchor, App, Modal, SelectionContext, Zoom},
    model::Event,
};
use chrono::{Duration, NaiveDate};

impl App {
    /// Gives the events of enabled calendars in the visible range, sorted by start and end.
    /// `selected_event` is an index into this list.
    pub fn visible_events(&self) -> Vec<&Event> {
        let (start, end) = self.view_range();
        let (visible_start_date, visible_end_date) = self.view_date_range();
        let enabled = self
            .snapshot
            .calendars
            .iter()
            .filter(|calendar| calendar.enabled)
            .map(|calendar| calendar.id.as_str())
            .collect::<std::collections::HashSet<_>>();
        let mut events = self
            .snapshot
            .events
            .iter()
            .filter(|event| {
                let intersects = if event.all_day_date_range().is_some() {
                    event.all_day_intersects_dates(visible_start_date, visible_end_date)
                } else {
                    event.start < end && event.end > start
                };
                intersects && enabled.contains(event.calendar_id.as_str())
            })
            .collect::<Vec<_>>();
        events.sort_by_key(|event| (!event.all_day, event.start, event.end));
        events
    }

    /// Gives the event that the keys act on: the search result in the search, else the
    /// selected visible event.
    pub fn selected_event_ref(&self) -> Option<&Event> {
        match self.modal() {
            Some(Modal::Search(search)) => self
                .search_results_for(&search.query)
                .get(search.selected)
                .copied(),
            _ => self
                .visible_events()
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
            self.selected_event = (self.selected_event + delta as usize).min(count - 1);
        }
    }

    /// Gives the day cells and the Tab selection one order: multi-day, all-day, then timed.
    pub(crate) fn month_cell_events(&self, date: NaiveDate) -> Vec<&Event> {
        let zone = self.clock.zone();
        let mut events = self
            .snapshot
            .events
            .iter()
            .filter(|event| {
                self.calendar(&event.calendar_id)
                    .is_some_and(|calendar| calendar.enabled)
                    && event.occurs_on_in(&zone, date)
            })
            .collect::<Vec<_>>();
        events.sort_by(|left, right| {
            let kind = |event: &&Event| {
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
            };
            kind(left)
                .cmp(&kind(right))
                .then_with(|| left.start.cmp(&right.start))
                .then_with(|| left.id.cmp(&right.id))
        });
        events
    }

    /// Moves the selection through the events of the active date, in the order of a day cell.
    /// With `wrap`, the move goes from the last event to the first one, as `Tab` does. Without
    /// it, the move stops at the first and the last event, as `j` and `k` do.
    pub(super) fn move_active_date_event_selection(&mut self, delta: isize, wrap: bool) {
        let visible = self.visible_events();
        // Tab walks the active date in display order. The selection stays an index into
        // `visible_events()`, so Tab skips a cell event outside the visible range.
        let indices = self
            .month_cell_events(self.active_date)
            .into_iter()
            .filter_map(|event| {
                visible
                    .iter()
                    .position(|candidate| std::ptr::eq(*candidate, event))
            })
            .collect::<Vec<_>>();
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
