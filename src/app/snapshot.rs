//! The swap of a new snapshot. The selection, the calendars of the sidebar and of the form,
//! and the Details target carry across it by identity, because an index can point to another
//! row after the swap.

use crate::{
    app::{App, Modal, Mode},
    model::Snapshot,
};

impl App {
    /// Replaces the snapshot and reconciles each state that points into it.
    pub(super) fn apply_snapshot(&mut self, snapshot: Snapshot) {
        let details_target_id = self.details_target_id();
        let selected_id = self.selection_to_keep();
        let selected_calendar_id = self
            .pending_calendar_selection
            .take()
            .or_else(|| self.calendar_id_at(self.selected_calendar));
        let form_calendar_id = self
            .event_form()
            .and_then(|form| self.calendar_id_at(form.calendar_index));
        let search_ids = self.selected_search_event_ids();
        self.snapshot = snapshot;
        self.reconcile_form_calendar(form_calendar_id);
        self.reconcile_sidebar_calendar(selected_calendar_id.as_deref());
        self.reconcile_selection(selected_id);
        self.reconcile_details(details_target_id);
        self.refresh_search_results_keeping(search_ids);
    }

    /// Gives the event of the open Details, also below another overlay.
    fn details_target_id(&self) -> Option<String> {
        self.interaction_context
            .as_ref()
            .filter(|_| {
                self.modal_stack
                    .iter()
                    .any(|modal| matches!(modal, Modal::Details { .. }))
            })
            .map(|context| context.occurrence_id.clone())
            .or_else(|| {
                (self.mode() == Mode::Details)
                    .then(|| self.selected_event_ref().map(|event| event.id.clone()))
                    .flatten()
            })
    }

    /// Gives the event to select after the swap: the identity of a confirmed change first, then
    /// the event of the open overlay, then the current selection.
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
    fn calendar_index(&self, id: &str) -> Option<usize> {
        self.snapshot
            .calendars
            .iter()
            .position(|calendar| calendar.id == id)
    }

    /// Keeps the calendar of the open event form. A removed calendar leaves the draft intact
    /// with an invalid index, so that a save cannot go to another calendar.
    fn reconcile_form_calendar(&mut self, id: Option<String>) {
        let Some(id) = id else {
            return;
        };
        let index = self.calendar_index(&id);
        let calendar_count = self.snapshot.calendars.len();
        if let Some(form) = self.event_form_mut() {
            form.calendar_index = index.unwrap_or(calendar_count);
        }
        if index.is_none() {
            self.set_error("The draft calendar was removed; choose another calendar");
        }
    }

    /// Keeps the selected calendar of the sidebar and the Calendar Manager.
    fn reconcile_sidebar_calendar(&mut self, id: Option<&str>) {
        if let Some(index) = id.and_then(|id| self.calendar_index(id)) {
            self.selected_calendar = index;
            return;
        }
        self.selected_calendar = self
            .selected_calendar
            .min(self.snapshot.calendars.len().saturating_sub(1));
        if id.is_some()
            && matches!(
                self.mode(),
                Mode::CalendarManager | Mode::CalendarManagerDetails
            )
        {
            self.set_notice("Selected calendar was removed");
        }
    }

    /// Selects the kept event again. A removed event clears the selection, so that its index
    /// does not select a neighbor.
    fn reconcile_selection(&mut self, id: Option<String>) {
        let Some(id) = id else {
            self.clamp_selection();
            return;
        };
        if !self.select_visible_event_id(&id) {
            self.clear_event_selection();
            self.set_notice("Selected event was removed");
        }
    }

    /// Closes the Details of a removed event, so that they never show the event of the
    /// fallback row.
    fn reconcile_details(&mut self, id: Option<String>) {
        if let Some(id) = id
            && !self.visible_events().iter().any(|event| event.id == id)
        {
            self.close_all_modals();
            self.interaction_context = None;
        }
    }
}
