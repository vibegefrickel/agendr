//! The refresh of the cache window, the visible ranges and the calendar metadata.

use super::WorkerUpdate;
use crate::{
    backend::CalendarBackend,
    cache::{Cache, DateRange},
    channel::SendOrDrop as _,
    model::{AuthorizationStatus, instant},
    range::{RangeLoader, RangePriority, RangeReason, RangeRequest},
};
use std::sync::Arc;
use tokio::sync::mpsc;

/// What a refresh does with the fetched ranges outside the cache window. The window refresh
/// does not see changes there, so a range that stays marked as fetched shows stale events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum OutsideCoverage {
    /// Keep the ranges, so that a later store change still finds the range that the user views.
    Keep,
    /// Forget the ranges at startup, because the store can change while agendr does not run.
    Forget,
    /// Forget the ranges and fetch them again at once, after a store change or a manual refresh.
    Refetch,
}

/// Loads one visible range. If the cache covers it, only `force_refresh` fetches it again.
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
        loader.refresh_range(request).await
    } else {
        loader.ensure_range(request).await
    };
    match result {
        Ok(snapshot) => {
            updates.send_or_drop(WorkerUpdate::Snapshot(snapshot));
            updates.send_or_drop(WorkerUpdate::RangeLoaded(request.id));
        }
        Err(error) => {
            updates.send_or_drop(WorkerUpdate::RangeFailed(
                request.id,
                format!("Could not load requested range: {error}"),
            ));
        }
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
    for range in released {
        let snapshot = loader
            .refresh_range(RangeRequest {
                id: 0,
                start: range.start,
                end: range.end,
                all_day_range: None,
                reason: RangeReason::EventKitChange,
                priority: RangePriority::Background,
            })
            .await?;
        updates.send_or_drop(WorkerUpdate::Snapshot(snapshot));
    }
    Ok(())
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

/// Makes sure that agendr has calendar access. Then it loads the metadata and all events of
/// the window.
async fn refresh_window(
    backend: &Arc<dyn CalendarBackend>,
    cache: &Cache,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    window: DateRange,
    outside: OutsideCoverage,
) -> Result<(), String> {
    ensure_full_access(backend, cache, updates).await?;
    load_calendar_metadata(backend, updates).await;
    let DateRange { start, end } = window;
    tracing::debug!(
        range_start = %instant::rfc3339(start),
        range_end = %instant::rfc3339(end),
        fetched_ranges = "overridden",
        "cache refresh authoritative"
    );
    let loader = RangeLoader::new(Arc::clone(backend), cache.clone());
    let snapshot = loader
        .refresh_range(RangeRequest {
            id: 0,
            start,
            end,
            all_day_range: None,
            reason: RangeReason::BackgroundRefresh,
            priority: RangePriority::Background,
        })
        .await?;
    updates.send_or_drop(WorkerUpdate::Snapshot(snapshot));
    tracing::debug!(snapshot = "updated", "cache refresh completed");
    if outside != OutsideCoverage::Keep {
        let released = cache
            .forget_coverage_outside(start, end)
            .map_err(|error| error.to_string())?;
        if outside == OutsideCoverage::Refetch {
            refetch_outside_window(&loader, updates, released).await?;
        }
    }
    Ok(())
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
