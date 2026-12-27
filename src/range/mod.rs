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

/// One range that the app wants in the cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RangeRequest {
    /// The id of the request. The worker sends it back in its updates.
    pub id: u64,
    /// The start of the range in UTC.
    pub start: Timestamp,
    /// The end of the range in UTC. The range excludes it.
    pub end: Timestamp,
    /// The calendar dates that a visible all-day row needs.
    ///
    /// The coverage uses only the UTC interval.
    pub all_day_range: Option<CalendarDateRange>,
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

/// The snapshot after a load and the first error of a failed chunk.
///
/// A failure before the first chunk or in the cache read gives no snapshot.
pub type LoadResult = Result<(Snapshot, Option<String>), String>;

/// The snapshot after a refresh and the first error of a failed chunk. A refresh that changed
/// no cache row gives no snapshot, because the app holds the cached events.
pub type RefreshResult = Result<(Option<Snapshot>, Option<String>), String>;

/// Tells whether a load changed a cache row, and gives the first error of a failed chunk.
type GapResult = Result<(bool, Option<String>), String>;

impl RangeLoader {
    /// Builds a loader over one backend and one cache.
    pub fn new(backend: Arc<dyn CalendarBackend>, cache: Cache) -> Self {
        Self { backend, cache }
    }

    /// Fetches only the gaps in the coverage.
    ///
    /// An empty response also counts as coverage, so that agendr does not ask for the range
    /// again. A covered range gives `None` and reads no snapshot, because the app holds the
    /// cached events. A write of another agendr process after the last snapshot still gives a
    /// snapshot.
    pub async fn ensure_range(
        &self,
        request: RangeRequest,
    ) -> Result<Option<(Snapshot, Option<String>)>, String> {
        let gaps = self
            .cache
            .missing_ranges(request.start, request.end)
            .map_err(|error| error.to_string())?;
        if gaps.is_empty() {
            return if self.changed_since_snapshot()? {
                self.with_snapshot(None).map(Some)
            } else {
                Ok(None)
            };
        }
        let (_, first_error) = self.load_gaps(gaps, request.all_day_range).await?;
        self.with_snapshot(first_error).map(Some)
    }

    /// Fetches the full range again, with or without coverage in the cache.
    ///
    /// A refresh after an `EventKit` change uses it. Navigation uses `ensure_range`.
    pub async fn refresh_range(&self, request: RangeRequest) -> LoadResult {
        let (_, first_error) = self
            .load_gaps(
                vec![DateRange {
                    start: request.start,
                    end: request.end,
                }],
                request.all_day_range,
            )
            .await?;
        self.with_snapshot(first_error)
    }

    /// Fetches several ranges again with one calendar read and gives one snapshot.
    ///
    /// A range that fails keeps its rows, and the next ranges still load. The snapshot comes
    /// with the first error.
    pub async fn refresh_ranges(&self, ranges: Vec<DateRange>) -> LoadResult {
        let (_, first_error) = self.load_gaps(ranges, None).await?;
        self.with_snapshot(first_error)
    }

    /// Fetches several ranges again and reads a snapshot only if the cache changed after the
    /// last snapshot.
    ///
    /// The periodic refresh uses it, so that a store without changes costs no cache read and
    /// no snapshot for the app. Another agendr process can write the same rows first, so an
    /// unchanged own write still compares the cache revision.
    pub async fn refresh_changed(
        &self,
        ranges: Vec<DateRange>,
        all_day_range: Option<CalendarDateRange>,
    ) -> RefreshResult {
        let (changed, first_error) = self.load_gaps(ranges, all_day_range).await?;
        if !changed && !self.changed_since_snapshot()? {
            return Ok((None, first_error));
        }
        self.with_snapshot(first_error)
            .map(|(snapshot, first_error)| (Some(snapshot), first_error))
    }

    /// Tells if the cache changed after the last snapshot of the app.
    fn changed_since_snapshot(&self) -> Result<bool, String> {
        self.cache
            .changed_since_snapshot()
            .map_err(|error| error.to_string())
    }

    /// Reads the snapshot that goes with the first error of a load.
    fn with_snapshot(&self, first_error: Option<String>) -> LoadResult {
        self.cache
            .load_snapshot()
            .map(|snapshot| (snapshot, first_error))
            .map_err(|error| error.to_string())
    }

    async fn load_gaps(
        &self,
        gaps: Vec<DateRange>,
        all_day_range: Option<CalendarDateRange>,
    ) -> GapResult {
        if gaps.is_empty() {
            return Ok((false, None));
        }
        let (calendars, mut changed) = match self.read_calendars().await {
            Ok(read) => read,
            Err(error) => {
                for &gap in &gaps {
                    self.forget_coverage_of(gap);
                }
                return Err(error);
            }
        };
        let ids = calendars
            .iter()
            .map(|calendar| calendar.id.clone())
            .collect::<Vec<_>>();
        let mut first_error = None;
        for gap in gaps.into_iter().flat_map(fetch_chunks) {
            match self.load_gap(gap, &ids, all_day_range).await {
                Ok(rows) => changed |= rows > 0,
                Err(error) => {
                    self.forget_coverage_of(gap);
                    first_error.get_or_insert(error);
                }
            }
        }
        Ok((changed, first_error))
    }

    /// Reads the calendars and saves them in the cache. Tells whether a calendar row changed.
    async fn read_calendars(&self) -> Result<(Vec<crate::model::CalendarInfo>, bool), String> {
        let calendars = self
            .backend
            .calendars()
            .await
            .map_err(|error| error.to_string())?;
        let changed = self
            .cache
            .save_calendars(&calendars)
            .map_err(|error| error.to_string())?;
        Ok((calendars, changed > 0))
    }

    /// Removes a range from the coverage after a failed load.
    ///
    /// The stale rows stay, so the coverage must not claim that they are fresh.
    fn forget_coverage_of(&self, gap: DateRange) {
        if let Err(error) = self.cache.forget_coverage(gap.start, gap.end) {
            tracing::warn!("could not forget the coverage of a failed range: {error}");
        }
    }

    /// Fetches one chunk and replaces its events in the cache. Gives the number of changed rows.
    ///
    /// If their log target is enabled, the diagnostics read the cache before and after.
    async fn load_gap(
        &self,
        gap: DateRange,
        ids: &[String],
        all_day_range: Option<CalendarDateRange>,
    ) -> Result<usize, String> {
        let trace = PIPELINE_TRACE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        // The counts need extra cache reads, so agendr reads only for an enabled log.
        let pipeline_debug = tracing::enabled!(target: PIPELINE, Level::DEBUG);
        let identity_debug = tracing::enabled!(target: IDENTITY, Level::DEBUG);
        let cache_before = if pipeline_debug {
            self.cache
                .diagnostic_snapshot()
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
        let changed = self
            .cache
            .replace_events(gap.start, gap.end, &events)
            .map_err(|error| error.to_string())?;
        let persisted = if identity_debug || pipeline_debug {
            let snapshot = self
                .cache
                .diagnostic_snapshot()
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
        Ok(changed)
    }
}

/// The longest span of one `fetchEvents` request.
///
/// `EventKit` matches only the first four years of a longer span. Without the limit, the cache
/// deletes the rest and marks it as fetched. Three years stay below the limit and keep the
/// default window in one request.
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
