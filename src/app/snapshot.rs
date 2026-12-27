//! The swap of a new snapshot. The selection and the calendars of the Calendar Manager and of
//! the form carry across it by identity. An index can point to another row after the swap.

use crate::{
    app::{App, CalendarManagerFocus, Modal, Mode, history::MutationState},
    model::Snapshot,
};

impl App {
    /// Replaces the snapshot and reconciles each state that points into it.
    pub(super) fn apply_snapshot(&mut self, mut snapshot: Snapshot) {
        self.keep_pending_calendar_toggles(&mut snapshot);
        let selected_id = self.selection_to_keep();
        let selected_calendar_id = self
            .pending_calendar_selection
            .take()
            .unwrap_or_else(|| self.calendar_id_at(self.selected_calendar));
        let form_calendar_id = self
            .event_form()
            .and_then(|form| self.calendar_id_at(form.calendar_index));
        let search_ids = self.selected_search_event_ids();
        self.snapshot = snapshot;
        self.reconcile_form_calendar(form_calendar_id);
        self.reconcile_selected_calendar(selected_calendar_id.as_deref());
        self.reconcile_selection(selected_id);
        self.refresh_search_results_keeping(search_ids);
    }

    /// Keeps the visibility of each toggle that the snapshot does not show yet. A snapshot that
    /// shows the toggle, or that lost the calendar, ends it.
    ///
    /// shortcut: when the worker cannot store a toggle, the entry stays for the session. The
    /// status line shows the error, and the next start shows the stored state. Upgrade to a
    /// failure update per toggle if a cache write fails in normal use.
    fn keep_pending_calendar_toggles(&mut self, snapshot: &mut Snapshot) {
        self.pending_calendar_toggles.retain(|id, enabled| {
            snapshot
                .calendars
                .iter_mut()
                .find(|calendar| calendar.id == *id)
                .is_some_and(|calendar| {
                    let pending = calendar.enabled != *enabled;
                    calendar.enabled = *enabled;
                    pending
                })
        });
    }

    /// Gives the event to select after the swap. The identity of a confirmed change comes
    /// first, then the event of the open overlay, then the current selection.
    fn selection_to_keep(&mut self) -> Option<String> {
        self.pending_selection
            .take()
            .or_else(|| {
                self.interaction_context
                    .as_ref()
                    .map(|context| context.occurrence_id.clone())
            })
            .or_else(|| self.selected_event_ref().map(|event| event.id.clone()))
    }

    /// Gives the identity of the calendar at `index`, so that a new snapshot finds it again.
    fn calendar_id_at(&self, index: usize) -> Option<String> {
        self.snapshot
            .calendars
            .get(index)
            .map(|calendar| calendar.id.clone())
    }

    /// Finds a calendar again by its identity, because a new snapshot can reorder the list.
    pub(super) fn calendar_index(&self, id: &str) -> Option<usize> {
        self.snapshot
            .calendars
            .iter()
            .position(|calendar| calendar.id == id)
    }

    /// Keeps the calendar of the open event form. A removed calendar leaves the draft intact
    /// with an invalid index, so that a save cannot go to another calendar.
    /// A form that lost its calendar before keeps an invalid index, also when the list grows.
    fn reconcile_form_calendar(&mut self, id: Option<String>) {
        let calendar_count = self.snapshot.calendars.len();
        let Some(id) = id else {
            if let Some(form) = self.event_form_mut() {
                form.calendar_index = calendar_count;
            }
            return;
        };
        let index = self.calendar_index(&id);
        if let Some(form) = self.event_form_mut() {
            form.calendar_index = index.unwrap_or(calendar_count);
        }
        if index.is_none() {
            self.set_error("The draft calendar was removed; choose another calendar");
        }
    }

    /// Keeps the selected calendar of the Calendar Manager. If the calendar of the details pane
    /// is gone, the form and every popup above it close, and the focus returns to the list.
    fn reconcile_selected_calendar(&mut self, id: Option<&str>) {
        let details_removed = self
            .calendar_details()
            .is_some_and(|form| self.calendar_index(&form.calendar_id).is_none());
        if details_removed {
            self.mutation_state = MutationState::Idle;
            self.reset_modals_to(Modal::CalendarManager(CalendarManagerFocus::List));
        }
        if let Some(index) = id.and_then(|id| self.calendar_index(id)) {
            self.selected_calendar = index;
            return;
        }
        self.selected_calendar = self
            .selected_calendar
            .min(self.snapshot.calendars.len().saturating_sub(1));
        if id.is_some() && matches!(self.mode(), Mode::CalendarManager | Mode::CalendarDetails) {
            self.set_notice("Selected calendar was removed");
        }
    }

    /// Selects the kept event again. An event outside the view clears the selection, so that
    /// its index does not select a neighbor. Only an event that left the snapshot is removed.
    fn reconcile_selection(&mut self, id: Option<String>) {
        let Some(id) = id else {
            self.clamp_selection();
            return;
        };
        if self.select_visible_event_id(&id) {
            return;
        }
        self.clear_event_selection();
        if !self.snapshot.events.iter().any(|event| event.id == id) {
            self.set_notice("Selected event was removed");
        }
    }
}
