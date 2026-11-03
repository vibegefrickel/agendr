//! The modal stack: the open overlays, the state that each overlay owns, and the interaction
//! context that a modal returns to.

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
    QuickAdd,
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
    /// The Quick Add input line.
    QuickAdd(String),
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
            Self::QuickAdd(_) => Mode::QuickAdd,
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
    /// Gives the kind of the top overlay, or `Normal` when no overlay is open.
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

    /// Turn the current overlay into its next step without adding another
    /// return level. Selecting a recurrence scope, for example, replaces the
    /// scope picker with the event form; cancelling the form returns to the
    /// original caller, not to a stale scope picker.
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
        self.modal_stack.clear();
        self.editor_mutation_session = None;
        self.modal_stack.push(modal);
    }

    /// Forgets the saving editor when a new editor opens, so that an old reply cannot close it.
    fn release_editor_session_for(&mut self, modal: &Modal) {
        if matches!(modal, Modal::Form(_) | Modal::QuickAdd(_)) {
            self.editor_mutation_session = None;
        }
    }

    /// Tells whether the stack holds the event editor, also below the discard question.
    pub(super) fn editor_is_open(&self) -> bool {
        self.event_form().is_some() || self.mode() == Mode::QuickAdd
    }

    pub(super) fn interaction_context_for(&self, event: &Event) -> InteractionContext {
        InteractionContext {
            source_view: self.view,
            source_active_date: self.active_date,
            occurrence_id: event.id.clone(),
            occurrence_local_date: event.display_start_date_in(&self.clock.zone()),
            provider_id: event.provider_id.clone(),
            calendar_id: event.calendar_id.clone(),
            canonical_occurrence_start: event.start,
        }
    }

    pub(super) fn ensure_interaction_context(&mut self, event: &Event) {
        if self
            .interaction_context
            .as_ref()
            .is_none_or(|context| context.occurrence_id != event.id)
        {
            self.interaction_context = Some(self.interaction_context_for(event));
        }
    }

    fn restore_interaction_context(&mut self) -> bool {
        let Some((view, date, id)) = self.interaction_context.as_ref().map(|context| {
            (
                context.source_view,
                context.source_active_date,
                context.occurrence_id.clone(),
            )
        }) else {
            return false;
        };
        self.view = view;
        self.active_date = date;
        self.select_visible_event_id(&id)
    }

    pub(super) fn close_details(&mut self) {
        let context = self.interaction_context.clone();
        self.leave_modal();
        if let Some(context) = context {
            self.view = context.source_view;
            self.active_date = context.source_active_date;
            if !self.select_visible_event_id(&context.occurrence_id) {
                self.clear_event_selection();
            }
        }
        self.interaction_context = None;
    }

    /// Closes the event form on top of the stack and returns to its caller.
    pub(super) fn finish_editor_cancel(&mut self) {
        self.mutation_state = MutationState::Idle;
        self.leave_modal();
        // A Details-origin editor returns to its still-live Details frame.
        // A direct editor return restores the concrete occurrence to its
        // source view and then releases the short-lived anchor.
        if self.mode() != Mode::Details {
            self.finish_interaction_return();
        }
    }

    pub(super) fn finish_interaction_return(&mut self) {
        self.restore_interaction_context();
        self.interaction_context = None;
    }

    /// Changes the scroll offset of the Details or the Help overlay on top of the stack.
    /// The Details offset stops at its limit, so that `k` moves the text at once.
    pub(super) fn scroll_modal(&mut self, change: impl FnOnce(u16) -> u16) {
        let limit = self.details_scroll_limit.unwrap_or(u16::MAX);
        match self.modal_mut() {
            Some(Modal::Details { scroll }) => *scroll = change(*scroll).min(limit),
            Some(Modal::Help { scroll }) => *scroll = change(*scroll),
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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::{
        View,
        palette::PaletteCommand,
        test_support::{app_with_mock_events, key},
        timeline::TimelineViewportOwner,
    };
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    #[tokio::test]
    async fn modal_stack_returns_palette_after_cancelling_date_jump() {
        let (mut app, _) = app_with_mock_events().await;

        app.handle_key(key(':'));
        assert_eq!(app.mode(), Mode::Palette);
        assert_eq!(app.modal_stack.len(), 1);
        app.execute_palette(PaletteCommand::GoToDate);
        assert_eq!(app.mode(), Mode::DateJump);
        assert_eq!(app.modal_stack.len(), 2);

        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Palette);
        assert_eq!(app.modal_stack.len(), 1);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Normal);
        assert!(app.modal_stack.is_empty());
    }

    #[tokio::test]
    async fn details_actions_return_to_details_without_losing_context() {
        let (mut app, _) = app_with_mock_events().await;
        app.selected_event = 1;
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Details);
        app.scroll_modal(|_| 4);
        let selected_id = app.selected_event_ref().unwrap().id.clone();

        app.handle_key(key('e'));
        assert_eq!(app.mode(), Mode::Form);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Details);
        assert_eq!(app.detail_scroll(), Some(4));
        assert_eq!(app.selected_event_ref().unwrap().id, selected_id);

        app.handle_key(key('d'));
        assert_eq!(app.mode(), Mode::Delete);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Details);
        assert_eq!(app.selected_event_ref().unwrap().id, selected_id);
    }

    #[tokio::test]
    async fn recurring_scope_and_dirty_discard_confirm_restore_their_callers() {
        let (mut app, _) = app_with_mock_events().await;
        app.selected_event = 0;
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.handle_key(key('e'));
        assert_eq!(app.mode(), Mode::RecurringEditScope);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Details);

        app.leave_modal();
        app.selected_event = 1;
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.handle_key(key('e'));
        app.handle_key(key('x'));
        assert!(app.event_form().unwrap().dirty);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::DiscardConfirm);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Form);
        assert!(app.event_form().is_some());
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::DiscardConfirm);
        app.handle_key(key('n'));
        assert_eq!(app.mode(), Mode::Details);
        assert!(app.event_form().is_none());
    }

    #[tokio::test]
    async fn details_anchor_survives_row_changes_and_close_restores_the_occurrence() {
        let (mut app, _) = app_with_mock_events().await;
        let original_id = app.selected_event_ref().unwrap().id.clone();
        app.view = View::Day;
        app.timeline_start_minute = 11 * 60;
        app.timeline_viewport_owner = TimelineViewportOwner::Manual;
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Details);

        // A refresh can reorder the stored selection index while Details is
        // open. Its action must still resolve the anchored occurrence.
        app.selected_event = 1;
        assert_eq!(app.details_event_ref().unwrap().id, original_id);
        app.handle_key(key('e'));
        assert_eq!(
            app.recurring_mutation()
                .map(|pending| pending.event_id.as_str()),
            Some(original_id.as_str())
        );
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Details);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Normal);
        assert_eq!(app.selected_event_ref().unwrap().id, original_id);
        assert_eq!(app.timeline_start_minute, 11 * 60);
        assert_eq!(app.timeline_viewport_owner, TimelineViewportOwner::Manual);
    }

    #[tokio::test]
    async fn duplicate_cancel_returns_to_details_with_the_original_occurrence() {
        let (mut app, _) = app_with_mock_events().await;
        app.selected_event = app
            .visible_events()
            .iter()
            .position(|event| !event.has_recurrence)
            .unwrap();
        let original_id = app.selected_event_ref().unwrap().id.clone();
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Char('D'), KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Form);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Details);
        assert_eq!(app.details_event_ref().unwrap().id, original_id);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.selected_event_ref().unwrap().id, original_id);
    }

    #[tokio::test]
    async fn the_date_jump_types_into_its_own_buffer_and_not_into_the_palette() {
        let (mut app, _) = app_with_mock_events().await;
        app.handle_key(key(':'));
        for character in "date".chars() {
            app.handle_key(key(character));
        }
        app.execute_palette(PaletteCommand::GoToDate);
        for character in "2026".chars() {
            app.handle_key(key(character));
        }
        assert_eq!(app.input_line(), Some("2026"));

        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Palette);
        assert_eq!(app.query_list().unwrap().query, "");
    }

    #[tokio::test]
    async fn a_confirmed_save_closes_the_editor_below_the_discard_question() {
        let (mut app, _) = app_with_mock_events().await;
        app.handle_key(key('n'));
        app.handle_key(key('x'));
        let save = app
            .handle_key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
            .unwrap();
        let session = crate::app::test_support::dispatch_session(&mut app, save);
        app.handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::DiscardConfirm);

        app.apply_update(crate::app::WorkerUpdate::MutationSucceeded {
            session,
            effect: crate::app::MutationEffect::Created {
                event_id: "created".into(),
                interval: (chrono::Utc::now(), chrono::Utc::now()),
            },
        });
        assert_eq!(app.mode(), Mode::Normal);
        assert!(app.event_form().is_none());
    }

    #[tokio::test]
    async fn the_details_scroll_stops_at_the_limit_of_the_renderer() {
        let (mut app, _) = app_with_mock_events().await;
        app.selected_event = 1;
        app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(app.mode(), Mode::Details);
        app.limit_details_scroll(3);

        for _ in 0..40 {
            app.handle_key(key('j'));
        }
        assert_eq!(app.detail_scroll(), Some(3));
        app.handle_key(key('k'));
        assert_eq!(app.detail_scroll(), Some(2));

        // A smaller limit, for example after a resize, pulls the offset back at once.
        app.limit_details_scroll(1);
        assert_eq!(app.detail_scroll(), Some(1));
    }
}
