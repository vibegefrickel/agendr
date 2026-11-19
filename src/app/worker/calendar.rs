//! The calendar changes: the visibility toggle and the create, rename, color and delete requests.

use super::{WorkerTask, WorkerUpdate};
use crate::{
    backend::{BackendError, CalendarBackend},
    cache::Cache,
    channel::SendOrDrop as _,
    model::{
        CalendarError, CreateCalendarRequest, DeleteCalendarRequest, RenameCalendarRequest,
        SetCalendarColorRequest,
    },
};
use std::sync::Arc;
use tokio::sync::mpsc;

impl WorkerTask {
    /// The visibility toggle changes only the cache. The UI gets the new snapshot.
    pub(super) fn set_calendar_enabled(&self, id: &str, enabled: bool) {
        match self
            .cache
            .set_calendar_enabled(id, enabled)
            .and_then(|()| self.cache.load_snapshot())
        {
            Ok(snapshot) => self.updates.send_or_drop(WorkerUpdate::Snapshot(snapshot)),
            Err(error) => self
                .updates
                .send_or_drop(WorkerUpdate::Error(error.to_string())),
        }
    }

    /// Shows the saving state first, because a create can take seconds in `EventKit`.
    pub(super) async fn create_calendar(&self, request: CreateCalendarRequest) {
        self.updates.send_or_drop(WorkerUpdate::CalendarSaving);
        let change = self.backend.create_calendar(request);
        self.run_calendar_change(
            change,
            WorkerUpdate::CalendarCreateSucceeded,
            WorkerUpdate::CalendarCreateFailed,
            "Calendar created",
        )
        .await;
    }

    /// Shows the saving state first, so that the manager blocks a second rename.
    pub(super) async fn rename_calendar(&self, request: RenameCalendarRequest) {
        self.updates.send_or_drop(WorkerUpdate::CalendarSaving);
        let change = self.backend.rename_calendar(request);
        self.run_calendar_change(
            change,
            WorkerUpdate::CalendarRenameSucceeded,
            WorkerUpdate::CalendarRenameFailed,
            "Calendar renamed",
        )
        .await;
    }

    /// Shows the saving state first, so that the manager blocks a second color change.
    pub(super) async fn set_calendar_color(&self, request: SetCalendarColorRequest) {
        self.updates.send_or_drop(WorkerUpdate::CalendarSaving);
        let change = self.backend.set_calendar_color(request);
        self.run_calendar_change(
            change,
            WorkerUpdate::CalendarColorSucceeded,
            WorkerUpdate::CalendarColorFailed,
            "Calendar color changed",
        )
        .await;
    }

    /// Deletes a calendar. The UI sets the deleting state itself. A saving state from the
    /// worker replaces it, so the delete sends none.
    pub(super) async fn delete_calendar(&self, request: DeleteCalendarRequest) {
        let change = self.backend.delete_calendar(request);
        self.run_calendar_change(
            change,
            WorkerUpdate::CalendarDeleteSucceeded,
            WorkerUpdate::CalendarDeleteFailed,
            "Calendar deleted",
        )
        .await;
    }

    /// Sends the result of one calendar change. Each change alters the calendar list, so a
    /// success reloads it. `action` names the change in a reload error.
    async fn run_calendar_change<T>(
        &self,
        change: impl Future<Output = Result<T, BackendError>>,
        succeeded: fn(T) -> WorkerUpdate,
        failed: fn(CalendarError) -> WorkerUpdate,
        action: &str,
    ) {
        match change.await {
            Ok(response) => {
                self.updates.send_or_drop(succeeded(response));
                refresh_calendar_metadata(&self.backend, &self.cache, &self.updates, action).await;
            }
            Err(error) => {
                self.updates
                    .send_or_drop(failed(calendar_error_from_backend(error)));
            }
        }
    }
}

/// Maps a backend error to the calendar error that the Calendar Manager shows.
fn calendar_error_from_backend(error: BackendError) -> CalendarError {
    match error {
        BackendError::Calendar(error) => error,
        BackendError::PermissionDenied => CalendarError::PermissionDenied,
        BackendError::Unsupported(_) => CalendarError::Unsupported,
        _ => CalendarError::Internal,
    }
}

/// Reloads the calendar list after a calendar change. `action` names the change in the error.
async fn refresh_calendar_metadata(
    backend: &Arc<dyn CalendarBackend>,
    cache: &Cache,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    action: &str,
) {
    match backend.calendars().await {
        Ok(calendars) => match cache
            .save_calendars(&calendars)
            .and_then(|()| cache.load_snapshot())
        {
            Ok(snapshot) => {
                updates.send_or_drop(WorkerUpdate::Snapshot(snapshot));
            }
            Err(error) => {
                updates.send_or_drop(WorkerUpdate::Error(format!(
                    "{action}, but local metadata refresh failed: {error}"
                )));
            }
        },
        Err(error) => {
            updates.send_or_drop(WorkerUpdate::Error(format!(
                "{action}, but metadata refresh failed: {error}"
            )));
        }
    }
}
