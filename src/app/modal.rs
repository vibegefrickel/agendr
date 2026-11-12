//! The modal stack: the open overlays, the state of each overlay, and the interaction context
//! that a modal returns to.

use crate::{
    app::{
        App, InteractionContext,
        calendar_forms::{CalendarDeleteConfirmation, CalendarForm, CalendarTextForm},
        event_form::{DeleteFlow, EventForm, RecurringMutation},
        history::MutationState,
    },
    model::Event,
};

/// The kind of the current overlay, without its data. Key routing, the footer and the tests
/// match on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Calendars,
    CalendarManager,
    CalendarManagerDetails,
    CalendarCreate,
    CalendarRename,
    CalendarColor,
    CalendarDeleteConfirm,
    InsertLine,
    Details,
    Search,
    Palette,
    DateJump,
    Form,
    DiscardConfirm,
    Delete,
    RecurringEditScope,
    RecurringDeleteScope,
    Help,
}

impl Mode {
    /// Tells the screens that replace the calendar view with the Calendar Manager.
    pub fn is_calendar_manager(self) -> bool {
        matches!(
            self,
            Self::CalendarManager
                | Self::CalendarManagerDetails
                | Self::CalendarCreate
                | Self::CalendarRename
                | Self::CalendarColor
                | Self::CalendarDeleteConfirm
        )
    }
}

/// A typed query and the selected row of its result list. The search and the palette use it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QueryList {
    pub query: String,
    pub selected: usize,
    /// The ranked matches of the search as indices into `Snapshot::events`. When the query or
    /// the snapshot changes, the search refreshes it. The palette leaves it empty.
    /// A caller that sets `query` directly must call `App::refresh_search_results`.
    pub(crate) result_indices: Vec<usize>,
}

impl QueryList {
    /// Moves the selection down, but not past the last of `count` rows.
    pub(super) fn select_next(&mut self, count: usize) {
        if count > 0 {
            self.selected = (self.selected + 1).min(count - 1);
        }
    }

    /// Moves the selection up, but not past the first row.
    pub(super) fn select_previous(&mut self) {
        self.selected = self.selected.saturating_sub(1);
    }

    /// Adds a character and selects the first row, because the result list changes.
    pub(super) fn push(&mut self, character: char) {
        self.query.push(character);
        self.selected = 0;
    }

    /// Removes the last character and selects the first row, because the result list changes.
    pub(super) fn pop(&mut self) {
        self.query.pop();
        self.selected = 0;
    }
}

/// One open overlay. Each variant owns the state that only this overlay uses, so that an
/// overlay and its data cannot disagree.
#[derive(Debug, Clone)]
pub enum Modal {
    /// The calendar sidebar has the key focus.
    Calendars,
    CalendarManager,
    CalendarManagerDetails,
    CalendarCreate(CalendarForm),
    /// The rename or the color form. The attribute of the form gives the mode.
    CalendarEdit(CalendarTextForm),
    CalendarDeleteConfirm(CalendarDeleteConfirmation),
    /// The insert line of a new event on the active date.
    InsertLine(String),
    Details {
        scroll: u16,
    },
    Search(QueryList),
    Palette(QueryList),
    /// The input line of the date jump.
    DateJump(String),
    /// The event editor. The box keeps the other variants small.
    Form(Box<EventForm>),
    /// The unsaved-changes question. The form stays in the frame below.
    DiscardConfirm,
    Delete(DeleteFlow),
    /// The scope question of a recurring event. The action gives the mode.
    RecurringScope(RecurringMutation),
    Help {
        scroll: u16,
    },
}

impl Modal {
    /// Gives the kind of this overlay.
    pub fn mode(&self) -> Mode {
        match self {
            Self::Calendars => Mode::Calendars,
            Self::CalendarManager => Mode::CalendarManager,
            Self::CalendarManagerDetails => Mode::CalendarManagerDetails,
            Self::CalendarCreate(_) => Mode::CalendarCreate,
            Self::CalendarEdit(form) => form.attribute.mode(),
            Self::CalendarDeleteConfirm(_) => Mode::CalendarDeleteConfirm,
            Self::InsertLine(_) => Mode::InsertLine,
            Self::Details { .. } => Mode::Details,
            Self::Search(_) => Mode::Search,
            Self::Palette(_) => Mode::Palette,
            Self::DateJump(_) => Mode::DateJump,
            Self::Form(_) => Mode::Form,
            Self::DiscardConfirm => Mode::DiscardConfirm,
            Self::Delete(_) => Mode::Delete,
            Self::RecurringScope(pending) => pending.mode(),
            Self::Help { .. } => Mode::Help,
        }
    }
}

impl App {
    /// Gives the kind of the top overlay. If no overlay is open, it gives `Normal`.
    pub fn mode(&self) -> Mode {
        self.modal().map_or(Mode::Normal, Modal::mode)
    }

    /// Gives the top overlay with its state. The renderer draws from it.
    pub fn modal(&self) -> Option<&Modal> {
        self.modal_stack.last()
    }

    /// Gives the top overlay for a change of its state.
    pub(super) fn modal_mut(&mut self) -> Option<&mut Modal> {
        self.modal_stack.last_mut()
    }

    /// Tells whether the Calendar Manager replaces the calendar view. A popup above the
    /// manager, such as the Help, keeps the manager as the background.
    pub fn in_calendar_manager(&self) -> bool {
        self.modal_stack
            .iter()
            .any(|modal| modal.mode().is_calendar_manager())
    }

    /// Tells whether a popup covers the grid. The sidebar focus covers nothing.
    pub fn popup_is_open(&self) -> bool {
        self.in_calendar_manager()
            || self
                .modal()
                .is_some_and(|modal| !matches!(modal, Modal::Calendars))
    }

    /// Gives the form of the open event editor. The form stays below the discard question.
    pub fn event_form(&self) -> Option<&EventForm> {
        self.modal_stack.iter().rev().find_map(|modal| match modal {
            Modal::Form(form) => Some(&**form),
            _ => None,
        })
    }

    /// Gives the form of the open event editor for a change.
    pub fn event_form_mut(&mut self) -> Option<&mut EventForm> {
        self.modal_stack
            .iter_mut()
            .rev()
            .find_map(|modal| match modal {
                Modal::Form(form) => Some(&mut **form),
                _ => None,
            })
    }

    /// Opens an overlay on top of the current one. Leaving it returns to the current one.
    pub(crate) fn enter_modal(&mut self, modal: Modal) {
        self.release_editor_session_for(&modal);
        if matches!(modal, Modal::Details { .. }) {
            // The limit of the last Details event does not fit the new event.
            self.details_scroll_limit = None;
        }
        self.modal_stack.push(modal);
    }

    /// Replaces the top overlay with its next step and adds no return level. The event form
    /// that follows a scope question returns to the caller of the question, not to the question.
    pub(super) fn replace_modal(&mut self, modal: Modal) {
        self.release_editor_session_for(&modal);
        if let Some(top) = self.modal_stack.last_mut() {
            *top = modal;
        } else {
            self.modal_stack.push(modal);
        }
    }

    /// Closes the top overlay and returns to the overlay below it, or to the normal mode.
    pub(super) fn leave_modal(&mut self) {
        self.modal_stack.pop();
        if !self.editor_is_open() {
            self.editor_mutation_session = None;
        }
    }

    /// Closes every overlay and returns to the normal mode.
    pub(crate) fn close_all_modals(&mut self) {
        self.modal_stack.clear();
        self.editor_mutation_session = None;
    }

    /// Closes every overlay and opens `modal` as the only one. The sidebar focus and the
    /// Calendar Manager are screens that never return to an older overlay.
    pub(super) fn reset_modals_to(&mut self, modal: Modal) {
        self.close_all_modals();
        self.modal_stack.push(modal);
    }

    /// Forgets the saving editor at the open of a new editor, so that an old reply cannot close it.
    fn release_editor_session_for(&mut self, modal: &Modal) {
        if matches!(modal, Modal::Form(_) | Modal::InsertLine(_)) {
            self.editor_mutation_session = None;
        }
    }

    /// Tells whether the stack holds the event editor, also below the discard question.
    pub(super) fn editor_is_open(&self) -> bool {
        self.event_form().is_some() || self.mode() == Mode::InsertLine
    }

    /// Records the occurrence of an overlay and the zoom that the overlay returns to.
    pub(super) fn interaction_context_for(&self, event: &Event) -> InteractionContext {
        InteractionContext {
            source_zoom: self.zoom,
            source_active_date: self.active_date,
            occurrence_id: event.id.clone(),
            occurrence_local_date: event.display_start_date_in(&self.clock.zone()),
            provider_id: event.provider_id.clone(),
            calendar_id: event.calendar_id.clone(),
            canonical_occurrence_start: event.start,
        }
    }

    /// Anchors the overlay to `event`. An anchor on the same occurrence stays as it is.
    pub(super) fn ensure_interaction_context(&mut self, event: &Event) {
        if self
            .interaction_context
            .as_ref()
            .is_none_or(|context| context.occurrence_id != event.id)
        {
            self.interaction_context = Some(self.interaction_context_for(event));
        }
    }

    /// Returns to the source zoom and selects the occurrence. If the occurrence is not visible
    /// there, it gives `false`.
    fn restore_interaction_context(&mut self) -> bool {
        let Some((zoom, date, id)) = self.interaction_context.as_ref().map(|context| {
            (
                context.source_zoom,
                context.source_active_date,
                context.occurrence_id.clone(),
            )
        }) else {
            return false;
        };
        self.zoom = zoom;
        self.active_date = date;
        self.select_visible_event_id(&id)
    }

    /// Closes the Details and returns to the source zoom with the occurrence selected.
    pub(super) fn close_details(&mut self) {
        self.leave_modal();
        if self.interaction_context.is_some() && !self.restore_interaction_context() {
            self.clear_event_selection();
        }
        self.interaction_context = None;
    }

    /// Closes the event form on top of the stack and returns to its caller.
    pub(super) fn finish_editor_cancel(&mut self) {
        self.mutation_state = MutationState::Idle;
        self.leave_modal();
        // An editor from the Details returns to the Details frame. An editor from the normal
        // mode restores the occurrence in its source view and then drops the anchor.
        if self.mode() != Mode::Details {
            self.finish_interaction_return();
        }
    }

    /// Restores the source view of the interaction and drops the anchor.
    pub(super) fn finish_interaction_return(&mut self) {
        self.restore_interaction_context();
        self.interaction_context = None;
    }

    /// Changes the scroll offset of the Details or the Help overlay on top of the stack.
    /// Each offset stops at its limit, so that `k` moves the text at once.
    pub(super) fn scroll_modal(&mut self, change: impl FnOnce(u16) -> u16) {
        let details_limit = self.details_scroll_limit.unwrap_or(u16::MAX);
        let help_limit = self.help_scroll_limit.unwrap_or(u16::MAX);
        match self.modal_mut() {
            Some(Modal::Details { scroll }) => *scroll = change(*scroll).min(details_limit),
            Some(Modal::Help { scroll }) => *scroll = change(*scroll).min(help_limit),
            _ => {}
        }
    }

    /// Sets the largest Details scroll offset. The renderer calls it with the wrapped height
    /// of the Details text minus the visible rows. A smaller limit moves the offset back.
    pub fn limit_details_scroll(&mut self, limit: u16) {
        self.details_scroll_limit = Some(limit);
        for modal in &mut self.modal_stack {
            if let Modal::Details { scroll } = modal {
                *scroll = (*scroll).min(limit);
            }
        }
    }

    /// Sets the largest Help scroll offset. The renderer calls it with the help rows that do
    /// not fit into the popup. A smaller limit moves the offset back.
    pub fn limit_help_scroll(&mut self, limit: u16) {
        self.help_scroll_limit = Some(limit);
        for modal in &mut self.modal_stack {
            if let Modal::Help { scroll } = modal {
                *scroll = (*scroll).min(limit);
            }
        }
    }
}

#[cfg(test)]
mod tests;
