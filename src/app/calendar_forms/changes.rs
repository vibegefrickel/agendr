//! The worker results of the calendar changes: the status text and the forms that close.
//! The rename and the color results go to the details pane (`details.rs`).

use super::CalendarManagerFocus;
use crate::{
    app::{App, Modal, Mode, history::MutationState},
    model::CalendarError,
};

/// The four calendar changes, so that one handler applies the worker result of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::app) enum CalendarChange {
    Create,
    Rename,
    Color,
    Delete,
}

impl CalendarChange {
    /// Gives the mode of the form that sends this change.
    const fn form_mode(self) -> Mode {
        match self {
            Self::Create => Mode::CalendarCreate,
            Self::Rename | Self::Color => Mode::CalendarDetails,
            Self::Delete => Mode::CalendarDeleteConfirm,
        }
    }

    /// Gives the status text after the provider accepted the change.
    pub(super) const fn success_message(self) -> &'static str {
        match self {
            Self::Create => "Calendar created",
            Self::Rename => "Calendar renamed",
            Self::Color => "Calendar color updated",
            Self::Delete => "Calendar deleted",
        }
    }

    /// Gives the status text for a provider error. Each change knows other errors.
    pub(super) const fn error_message(self, error: &CalendarError) -> &'static str {
        match self {
            Self::Create => match error {
                CalendarError::InvalidTitle => "Calendar title is required",
                CalendarError::InvalidColor => "Calendar color must use #RRGGBB",
                CalendarError::SourceNotFound => "Selected calendar source was not found",
                CalendarError::PermissionDenied => "Calendar access was denied",
                CalendarError::Unsupported => "Calendar creation is not supported",
                CalendarError::SourceUnavailable => "Selected calendar source is unavailable",
                _ => "Calendar could not be created",
            },
            Self::Rename => match error {
                CalendarError::InvalidTitle => "Calendar title is required",
                CalendarError::NotFound => "Calendar was not found",
                CalendarError::PermissionDenied => "Calendar access was denied",
                CalendarError::CannotModifyMetadata => {
                    "This calendar's metadata cannot be modified"
                }
                CalendarError::Unsupported => "Calendar renaming is not supported",
                _ => "Calendar could not be renamed",
            },
            Self::Color => match error {
                CalendarError::InvalidColor => "Calendar color must use #RRGGBB",
                CalendarError::NotFound => "Calendar was not found",
                CalendarError::PermissionDenied => "Calendar access was denied",
                CalendarError::CannotModifyMetadata => "Calendar metadata is read-only",
                CalendarError::Unsupported => "Calendar color changes are not supported",
                _ => "Calendar color could not be updated",
            },
            Self::Delete => match error {
                CalendarError::NotFound => "Calendar no longer exists",
                CalendarError::PermissionDenied
                | CalendarError::CannotDelete
                | CalendarError::ReadOnly => "Calendar deletion is not permitted",
                CalendarError::Unsupported => "Calendar deletion is not supported",
                _ => "Calendar could not be deleted",
            },
        }
    }
}

impl App {
    /// Closes the create form or the delete question of a confirmed calendar change. If the
    /// change has a calendar, it selects that calendar. Only the form that sent the change
    /// closes.
    pub(in crate::app) fn apply_calendar_success(
        &mut self,
        change: CalendarChange,
        calendar_id: Option<String>,
    ) {
        if let Some(id) = calendar_id {
            self.pending_calendar_selection = Some(Some(id));
        }
        if self.calendar_change_form_is_open(change) {
            if change == CalendarChange::Delete {
                self.pending_calendar_selection = Some(self.calendar_delete_neighbor());
            }
            self.mutation_state = MutationState::Idle;
            self.reset_modals_to(Modal::CalendarManager(CalendarManagerFocus::List));
        }
        self.set_notice(change.success_message());
    }

    /// Keeps the form of a failed change open for a retry. A failed delete closes its
    /// confirmation and goes back to the calendar manager.
    pub(in crate::app) fn apply_calendar_failure(
        &mut self,
        change: CalendarChange,
        error: &CalendarError,
    ) {
        if self.calendar_change_form_is_open(change) {
            self.mutation_state = MutationState::Failed;
            if change == CalendarChange::Delete {
                self.reset_modals_to(Modal::CalendarManager(CalendarManagerFocus::List));
            }
        }
        self.set_error(change.error_message(error));
    }

    /// Gives the calendar next to the one of the open delete question, so that the next
    /// snapshot does not report the deleted calendar as removed. The last calendar has none.
    fn calendar_delete_neighbor(&self) -> Option<String> {
        let Some(Modal::CalendarDeleteConfirm(confirmation)) = self.modal() else {
            return None;
        };
        let index = self.calendar_index(&confirmation.calendar_id)?;
        let calendars = &self.snapshot.calendars;
        calendars
            .get(index + 1)
            .or_else(|| calendars.get(index.checked_sub(1)?))
            .map(|calendar| calendar.id.clone())
    }

    /// Tells whether the form that sent `change` is still on top. A calendar change has no session.
    /// Each form open resets the state to `Idle`, so a reopened form is not the sender.
    fn calendar_change_form_is_open(&self, change: CalendarChange) -> bool {
        self.mode() == change.form_mode()
            && matches!(
                self.mutation_state,
                MutationState::Saving | MutationState::Deleting
            )
    }
}
