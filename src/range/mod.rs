//! Loads `EventKit` ranges into the cache.
//!
//! Each interval is a half-open UTC interval `[start, end)`. The loader fetches every calendar
//! that agendr can read. The Calendar Manager hides calendars only in the views, so the fetched
//! coverage does not depend on the visibility of a calendar.

mod diagnostics;

use crate::{
    backend::CalendarBackend,
    cache::{Cache, DateRange},
    model::{CalendarDateRange, FetchRequest, InstantRange, Snapshot},
};
use diagnostics::{
    GapDiagnostics, IDENTITY, PIPELINE, PIPELINE_TRACE_SEQUENCE, cache_identity_log, pipeline_log,
};
use jiff::{SignedDuration, Timestamp};
use std::sync::{Arc, atomic::Ordering};
use tracing::Level;

/// Why the app asks for a range. The loader keeps it in the request but does not read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RangeReason {
    /// The user sees one day or the agenda.
    VisibleDay,
    /// The user sees several days of a time grid.
    VisibleWeek,
    /// The user sees the Fortnight, the Month, the Year or the Years level.
    VisibleMonth,
    /// The agenda needs more days. No code sends this reason now.
    AgendaPage,
    /// A search result or a date jump needs the range. No code sends this reason now.
    SearchTarget,
    /// The app loads a range near the visible one in advance. No code sends this reason now.
    Preload,
    /// A change in the calendar store, from agendr or from another app, needs a refresh.
    EventKitChange,
    /// The periodic refresh of the worker, or `agendr debug-events`, asks for the range.
    BackgroundRefresh,
}

/// How urgent a range is. The loader keeps it in the request but does not read it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RangePriority {
    /// The refresh after a change that agendr made itself.
    Critical,
    /// The visible range after a move of the date or the zoom.
    Interactive,
    /// A range near the visible one. No code sends this priority now.
    Preload,
    /// A refresh after a change in the calendar store, and the periodic refresh.
    Background,
}

/// One range that the app wants in the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeRequest {
    /// The id of the request. The worker sends it back in its updates.
    pub id: u64,
    /// The start of the range in UTC.
    pub start: Timestamp,
    /// The end of the range in UTC. The range excludes it.
    pub end: Timestamp,
    /// The calendar dates that a visible all-day row needs. The coverage uses only the UTC
    /// interval.
    pub all_day_range: Option<CalendarDateRange>,
    /// Why the app asks for the range.
    pub reason: RangeReason,
    /// How urgent the range is.
    pub priority: RangePriority,
}

/// Fetches ranges from the backend and writes them into the cache.
pub struct RangeLoader {
    backend: Arc<dyn CalendarBackend>,
    cache: Cache,
}

impl std::fmt::Debug for RangeLoader {
    /// Shows the cache only: the backend trait object has no `Debug`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RangeLoader")
            .field("cache", &self.cache)
            .finish_non_exhaustive()
    }
}

impl RangeLoader {
    /// Builds a loader over one backend and one cache.
    pub fn new(backend: Arc<dyn CalendarBackend>, cache: Cache) -> Self {
        Self { backend, cache }
    }

    /// Fetches only the gaps in the coverage. An empty response also counts as coverage, so
    /// that agendr does not ask for the range again.
    pub async fn ensure_range(&self, request: RangeRequest) -> Result<Snapshot, String> {
        let gaps = self
            .cache
            .missing_ranges(request.start, request.end)
            .map_err(|error| error.to_string())?;
        self.load_gaps(gaps, request.all_day_range).await
    }

    /// Fetches the full range again, with or without coverage in the cache. A refresh after an
    /// `EventKit` change uses it. Navigation uses `ensure_range`, which asks `EventKit` only for
    /// the gaps.
    pub async fn refresh_range(&self, request: RangeRequest) -> Result<Snapshot, String> {
        self.load_gaps(
            vec![DateRange {
                start: request.start,
                end: request.end,
            }],
            request.all_day_range,
        )
        .await
    }

    async fn load_gaps(
        &self,
        gaps: Vec<DateRange>,
        all_day_range: Option<CalendarDateRange>,
    ) -> Result<Snapshot, String> {
        if gaps.is_empty() {
            return self
                .cache
                .load_snapshot()
                .map_err(|error| error.to_string());
        }
        let calendars = self
            .backend
            .calendars()
            .await
            .map_err(|error| error.to_string())?;
        self.cache
            .save_calendars(&calendars)
            .map_err(|error| error.to_string())?;
        let ids = calendars
            .iter()
            .map(|calendar| calendar.id.clone())
            .collect::<Vec<_>>();
        for gap in gaps.into_iter().flat_map(fetch_chunks) {
            self.load_gap(gap, &ids, all_day_range).await?;
        }
        self.cache
            .load_snapshot()
            .map_err(|error| error.to_string())
    }

    /// Fetches one chunk and replaces its events in the cache. If their log target is enabled,
    /// the diagnostics read the cache before and after.
    async fn load_gap(
        &self,
        gap: DateRange,
        ids: &[String],
        all_day_range: Option<CalendarDateRange>,
    ) -> Result<(), String> {
        let trace = PIPELINE_TRACE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        // The counts need extra cache reads, so agendr reads only for an enabled log.
        let pipeline_debug = tracing::enabled!(target: PIPELINE, Level::DEBUG);
        let identity_debug = tracing::enabled!(target: IDENTITY, Level::DEBUG);
        let cache_before = if pipeline_debug {
            self.cache
                .load_snapshot()
                .ok()
                .map(|snapshot| snapshot.events.len())
        } else {
            None
        };
        let events = self
            .backend
            .fetch_events(
                FetchRequest {
                    instant_range: InstantRange {
                        start: gap.start,
                        end: gap.end,
                    },
                    all_day_range,
                },
                ids,
            )
            .await
            .map_err(|error| error.to_string())?;
        let diagnostics = GapDiagnostics {
            trace,
            start: gap.start,
            end: gap.end,
            events: &events,
            cache_before,
        };
        pipeline_log(&diagnostics, "backend", None);
        cache_identity_log(&diagnostics, "before", None);
        self.cache
            .replace_events(gap.start, gap.end, &events)
            .map_err(|error| error.to_string())?;
        let persisted = if identity_debug || pipeline_debug {
            let snapshot = self
                .cache
                .load_snapshot()
                .map_err(|error| error.to_string())?;
            Some(snapshot.events)
        } else {
            None
        };
        if let Some(persisted) = &persisted {
            cache_identity_log(&diagnostics, "after", Some(persisted));
        }
        // A date directive enables only the event lines, so they run without the counts.
        pipeline_log(&diagnostics, "cache", persisted.as_deref());
        Ok(())
    }
}

/// The longest span of one `fetchEvents` request. `EventKit` matches only the first four years
/// of a longer span. Without the limit, the cache deletes the rest and marks it as fetched.
/// Three years stay below the limit and keep the default window in one request.
const MAX_FETCH_DAYS: i64 = 3 * 365;

/// Splits a gap into requests below the `EventKit` limit, so that each chunk records its own
/// coverage only after the backend returned it.
fn fetch_chunks(gap: DateRange) -> impl Iterator<Item = DateRange> {
    let span = SignedDuration::from_hours(MAX_FETCH_DAYS * 24);
    std::iter::successors(Some(gap.start), move |&start| {
        Some(start + span).filter(|&next| next < gap.end)
    })
    .map(move |start| DateRange {
        start,
        end: (start + span).min(gap.end),
    })
}

#[cfg(test)]
mod tests;
