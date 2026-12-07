//! The debug logs of the range loader. They never change the coverage or the cache.

use crate::model::instant;
use crate::model::{Event, duplicate_occurrence_ids};
use jiff::Timestamp;
use std::sync::atomic::AtomicU64;
use tracing::Level;

/// Numbers the gaps, so that the lines of one gap share a `trace` value.
pub(super) static PIPELINE_TRACE_SEQUENCE: AtomicU64 = AtomicU64::new(1);

/// The log target of the fetch-to-cache pipeline counts and events.
pub(super) const PIPELINE: &str = "agendr::range::pipeline";
/// The log target of the occurrence identity audit.
pub(super) const IDENTITY: &str = "agendr::range::identity";

/// One fetched gap, so that the pipeline and identity logs share their facts.
pub(super) struct GapDiagnostics<'a> {
    pub(super) trace: u64,
    pub(super) start: Timestamp,
    pub(super) end: Timestamp,
    pub(super) events: &'a [Event],
    pub(super) cache_before: Option<usize>,
}

/// Logs the counts of one gap at `debug`.
///
/// The lines with event titles are `trace` events in a `pipeline` span with the UTC start date,
/// so that a filter can select one day.
pub(super) fn pipeline_log(gap: &GapDiagnostics<'_>, phase: &str, persisted: Option<&[Event]>) {
    if tracing::enabled!(target: PIPELINE, Level::DEBUG) {
        let unique = gap
            .events
            .iter()
            .map(|event| &event.id)
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        tracing::debug!(
            target: PIPELINE,
            trace = gap.trace,
            phase,
            requested_start = %instant::rfc3339(gap.start),
            requested_end = %instant::rfc3339(gap.end),
            backend_events = gap.events.len(),
            backend_unique_ids = unique,
            recurring_events = gap.events.iter().filter(|event| event.has_recurrence).count(),
            cache_before = ?gap.cache_before,
            cache_after = ?persisted.map(<[Event]>::len),
            cache_write_mode = "replace",
            fetched_range_recorded = phase == "cache",
            "pipeline gap"
        );
    }
    for event in gap.events {
        tracing::trace_span!(target: PIPELINE, "pipeline", date = %instant::utc_datetime(event.start).date())
            .in_scope(|| {
                tracing::trace!(
                    target: PIPELINE,
                    trace = gap.trace,
                    phase,
                    title = ?event.title,
                    id = %event.id,
                    provider_id = event.provider_id.as_deref().unwrap_or("unavailable"),
                    series_id = event.series_id.as_deref().unwrap_or("unavailable"),
                    start = %instant::rfc3339(event.start),
                    calendar_id = %event.calendar_id,
                    "pipeline event"
                );
            });
    }
}

/// Logs the IDs that occur with different instants in one gap.
///
/// After the write, it also logs how many fetched occurrences the cache holds. Two occurrences
/// with one ID overwrite each other in the cache, so this log shows lost occurrences. IDs and
/// instants go to `debug`, the titles only to `trace`.
pub(super) fn cache_identity_log(
    gap: &GapDiagnostics<'_>,
    phase: &str,
    persisted: Option<&[Event]>,
) {
    if !tracing::enabled!(target: IDENTITY, Level::DEBUG) {
        return;
    }
    let unique_ids = gap
        .events
        .iter()
        .map(|event| event.id.as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    tracing::debug!(
        target: IDENTITY,
        phase,
        range_start = %instant::rfc3339(gap.start),
        range_end = %instant::rfc3339(gap.end),
        incoming_events = gap.events.len(),
        unique_ids,
        "identity gap"
    );
    for (id, occurrences) in duplicate_occurrence_ids(gap.events) {
        tracing::debug!(target: IDENTITY, id, occurrences = occurrences.len(), "identity duplicate");
        for event in occurrences {
            tracing::trace!(
                target: IDENTITY,
                id,
                start = %instant::rfc3339(event.start),
                end = %instant::rfc3339(event.end),
                provider_id = event.provider_id.as_deref().unwrap_or("unavailable"),
                series_id = event.series_id.as_deref().unwrap_or("unavailable"),
                calendar = %event.calendar_id,
                title = %event.title.replace(['\n', '\r'], " "),
                "identity duplicate occurrence"
            );
        }
    }
    let Some(persisted) = persisted else {
        return;
    };
    let surviving = gap
        .events
        .iter()
        .filter(|candidate| {
            persisted.iter().any(|event| {
                event.id == candidate.id
                    && event.start == candidate.start
                    && event.end == candidate.end
            })
        })
        .count();
    tracing::debug!(
        target: IDENTITY,
        phase,
        incoming_occurrences_surviving = surviving,
        incoming_occurrences_missing = gap.events.len().saturating_sub(surviving),
        "identity survival"
    );
}
