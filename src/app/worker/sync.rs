//! The refresh of the cache window, the visible ranges and the calendar metadata.

use super::WorkerUpdate;
use crate::{
    backend::CalendarBackend,
    cache::{Cache, DateRange},
    channel::SendOrDrop as _,
    model::{AuthorizationStatus, Snapshot, instant},
    range::{RangeLoader, RangeRequest},
};
use std::sync::Arc;
use tokio::sync::mpsc;

/// What a refresh does with the fetched ranges outside the cache window. The window refresh
/// does not see changes there, so a range that stays marked as fetched shows stale events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OutsideCoverage {
    /// Keep the ranges, so that a later store change still finds the range that the user views.
    Keep,
    /// Delete the ranges and their events at startup, because the store can change while agendr
    /// does not run.
    Forget,
    /// Forget the ranges and fetch them again at once, after a store change or a manual refresh.
    Refetch,
}

/// Loads one visible range. If the cache covers it, only `force_refresh` fetches it again. A
/// refresh that changed no cache row sends no snapshot.
pub(super) async fn load_visible_range(
    backend: &Arc<dyn CalendarBackend>,
    cache: &Cache,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    request: RangeRequest,
    force_refresh: bool,
) {
    updates.send_or_drop(WorkerUpdate::RangeStarted(request.id));
    let loader = RangeLoader::new(Arc::clone(backend), cache.clone());
    let result = if force_refresh {
        let range = DateRange {
            start: request.start,
            end: request.end,
        };
        loader
            .refresh_changed(vec![range], request.all_day_range)
            .await
    } else {
        loader.ensure_range(request).await.map(|loaded| {
            loaded.map_or((None, None), |(snapshot, first_error)| {
                (Some(snapshot), first_error)
            })
        })
    };
    let failure = match result {
        Ok((snapshot, first_error)) => {
            send_snapshot(updates, snapshot);
            first_error
        }
        Err(error) => Some(error),
    };
    updates.send_or_drop(match failure {
        None => WorkerUpdate::RangeLoaded(request.id),
        Some(error) => WorkerUpdate::RangeFailed(
            request.id,
            format!("Could not load requested range: {error}"),
        ),
    });
}

/// Sends the snapshot of a refresh that changed a cache row.
fn send_snapshot(updates: &mpsc::UnboundedSender<WorkerUpdate>, snapshot: Option<Snapshot>) {
    if let Some(snapshot) = snapshot {
        updates.send_or_drop(WorkerUpdate::Snapshot(snapshot));
    }
}

/// Sends one message for all metadata failures, because the UI shows one status at a time.
async fn load_calendar_metadata(
    backend: &Arc<dyn CalendarBackend>,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
) {
    let mut failures = Vec::new();
    match backend.calendar_capabilities().await {
        Ok(capabilities) => updates.send_or_drop(WorkerUpdate::CalendarCapabilities(capabilities)),
        Err(error) => failures.push(format!("capabilities: {error}")),
    }
    match backend.calendar_sources().await {
        Ok(sources) => updates.send_or_drop(WorkerUpdate::CalendarSources(sources)),
        Err(error) => failures.push(format!("sources: {error}")),
    }
    if !failures.is_empty() {
        updates.send_or_drop(WorkerUpdate::Error(format!(
            "Could not load calendar metadata: {}",
            failures.join("; ")
        )));
    }
}

/// Fetches the released ranges again, so that a viewed range outside the window shows the
/// store change at once. A range that fails stays unfetched, and the next view retries it.
async fn refetch_outside_window(
    loader: &RangeLoader,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    released: Vec<DateRange>,
) -> Result<(), String> {
    if released.is_empty() {
        return Ok(());
    }
    let (snapshot, first_error) = loader.refresh_changed(released, None).await?;
    send_snapshot(updates, snapshot);
    first_error.map_or(Ok(()), Err)
}

/// Refreshes the cache window and sends the syncing state around it. An error goes to the
/// status line.
pub(super) async fn synchronize(
    backend: &Arc<dyn CalendarBackend>,
    cache: &Cache,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    window: DateRange,
    outside: OutsideCoverage,
) {
    updates.send_or_drop(WorkerUpdate::Syncing(true));
    if let Err(error) = refresh_window(backend, cache, updates, window, outside).await {
        updates.send_or_drop(WorkerUpdate::Error(error));
    }
    updates.send_or_drop(WorkerUpdate::Syncing(false));
}

/// If `outside` asks for it, forgets the coverage outside the window. Then it makes sure that
/// agendr has calendar access and loads the metadata and all events of the window.
async fn refresh_window(
    backend: &Arc<dyn CalendarBackend>,
    cache: &Cache,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    window: DateRange,
    outside: OutsideCoverage,
) -> Result<(), String> {
    let DateRange { start, end } = window;
    // The forget comes first, so that a failed access check or window load still releases the
    // stale coverage outside the window.
    // At startup, the rows outside the window go too. Else search finds an event that another
    // device deleted, and the table grows by one day of rows each day.
    let released = match outside {
        OutsideCoverage::Keep => Vec::new(),
        OutsideCoverage::Forget => {
            cache
                .prune_outside(start, end)
                .map_err(|error| error.to_string())?;
            Vec::new()
        }
        OutsideCoverage::Refetch => cache
            .forget_coverage_outside(start, end)
            .map_err(|error| error.to_string())?,
    };
    ensure_full_access(backend, cache, updates).await?;
    load_calendar_metadata(backend, updates).await;
    tracing::debug!(
        range_start = %instant::rfc3339(start),
        range_end = %instant::rfc3339(end),
        fetched_ranges = "overridden",
        "cache refresh authoritative"
    );
    let loader = RangeLoader::new(Arc::clone(backend), cache.clone());
    let (snapshot, first_error) = if outside == OutsideCoverage::Forget {
        // The prune at startup removed rows that the app still shows.
        loader
            .refresh_range(RangeRequest {
                id: 0,
                start,
                end,
                all_day_range: None,
            })
            .await
            .map(|(snapshot, first_error)| (Some(snapshot), first_error))?
    } else {
        loader.refresh_changed(vec![window], None).await?
    };
    if first_error.is_none() {
        tracing::debug!(changed = snapshot.is_some(), "cache refresh completed");
        if snapshot.is_none() {
            updates.send_or_drop(WorkerUpdate::Synced);
        }
    }
    send_snapshot(updates, snapshot);
    // A failed window chunk does not stop the refetch, so that a viewed range outside the
    // window still shows the store change. The window error comes first.
    let outside_result = if outside == OutsideCoverage::Refetch {
        refetch_outside_window(&loader, updates, released).await
    } else {
        Ok(())
    };
    first_error.map_or(outside_result, Err)
}

/// If macOS has no answer yet, asks for the calendar access. Stores the state. Any state
/// other than full access is an error.
async fn ensure_full_access(
    backend: &Arc<dyn CalendarBackend>,
    cache: &Cache,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
) -> Result<(), String> {
    let mut authorization = backend
        .authorization_status()
        .await
        .map_err(|error| error.to_string())?;
    if authorization == AuthorizationStatus::NotDetermined {
        updates.send_or_drop(WorkerUpdate::Status(
            "agendr requires access to macOS calendars.".into(),
        ));
        authorization = backend
            .request_access()
            .await
            .map_err(|error| error.to_string())?;
    }
    cache
        .save_authorization(authorization)
        .map_err(|error| error.to_string())?;
    if authorization == AuthorizationStatus::FullAccess {
        return Ok(());
    }
    Err(match authorization {
        AuthorizationStatus::Denied => {
            "Calendar access denied. Enable it in System Settings → Privacy & Security → Calendars."
                .into()
        }
        AuthorizationStatus::Restricted => "Calendar access is restricted by macOS policy.".into(),
        AuthorizationStatus::WriteOnly => {
            "Full Calendar access is required to browse events.".into()
        }
        _ => "Calendar access is not available.".into(),
    })
}
