//! The calendar changes: the sidebar toggle and the create, rename, color and delete requests.

use super::{WorkerTask, WorkerUpdate};
use crate::{
    backend::{BackendError, CalendarBackend},
    cache::Cache,
    channel::SendOrDrop as _,
    model::CalendarError,
};
use std::sync::Arc;
use tokio::sync::mpsc;

impl WorkerTask {
    /// The sidebar toggle changes only the cache. The UI gets the new snapshot.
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

    /// Sends the result of one calendar change. Each change alters the calendar list, so a
    /// success reloads it. `action` names the change in a reload error.
    pub(super) async fn run_calendar_change<T>(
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
