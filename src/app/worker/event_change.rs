//! The event changes: create, update and delete, and the refresh of the ranges they touch.

use super::{EventMutation, Interval, MutationEffect, WorkerTask, WorkerUpdate};
use crate::{
    backend::{BackendError, CalendarBackend},
    cache::Cache,
    channel::SendOrDrop as _,
    model::{
        AlarmMutation, EventDraft, EventMutationTarget, EventSpan, EventTimeMutation,
        RecurrenceMutationScope,
    },
    range::{RangeLoader, RangePriority, RangeReason, RangeRequest},
};
use jiff::SignedDuration;
use std::sync::Arc;
use tokio::sync::mpsc;

impl WorkerTask {
    /// Routes one event change to its handler. Each reply carries the session, so that the UI
    /// drops the result of an editor that is gone.
    pub(super) async fn mutate_event(&self, session: u64, mutation: EventMutation) {
        match mutation {
            EventMutation::Create { event } => self.create_event(session, event).await,
            EventMutation::Update {
                event,
                span,
                recurrence_scope,
                alarms,
                time_mutation,
            } => {
                self.update_event(
                    session,
                    event,
                    span,
                    recurrence_scope,
                    alarms,
                    time_mutation,
                )
                .await;
            }
            EventMutation::Delete {
                event_id,
                span,
                recurrence_scope,
            } => {
                self.delete_event(session, event_id, span, recurrence_scope)
                    .await;
            }
        }
    }

    /// Creates the event and refreshes the range of the new event.
    async fn create_event(&self, session: u64, event: EventDraft) {
        self.updates
            .send_or_drop(WorkerUpdate::MutationSaving { session });
        match self.backend.create_event(event).await {
            Ok(created) => {
                let effect = MutationEffect::Created {
                    event_id: created.id.clone(),
                    interval: (created.start, created.end),
                };
                self.updates.send_or_drop(WorkerUpdate::MutationSucceeded {
                    session,
                    effect: effect.clone(),
                });
                refresh_mutation_effect(&self.backend, &self.cache, &self.updates, &effect).await;
            }
            Err(error) => {
                self.updates.send_or_drop(WorkerUpdate::MutationFailed {
                    session,
                    error: format!("Unable to save event: {error}"),
                });
            }
        }
    }

    /// Updates the event and refreshes its old and its new range.
    async fn update_event(
        &self,
        session: u64,
        event: EventDraft,
        span: EventSpan,
        recurrence_scope: Option<RecurrenceMutationScope>,
        alarms: AlarmMutation,
        time_mutation: EventTimeMutation,
    ) {
        self.updates
            .send_or_drop(WorkerUpdate::MutationSaving { session });
        let before = self.cached_interval(event.occurrence_id.as_deref());
        match self
            .backend
            .update_event(event, span, alarms, time_mutation)
            .await
        {
            Ok(updated) => {
                let effect = MutationEffect::Updated {
                    event_id: updated.id.clone(),
                    before_interval: before
                        .as_ref()
                        .ok()
                        .copied()
                        .flatten()
                        .unwrap_or((updated.start, updated.end)),
                    after_interval: (updated.start, updated.end),
                    recurrence_scope,
                };
                self.updates.send_or_drop(WorkerUpdate::MutationSucceeded {
                    session,
                    effect: effect.clone(),
                });
                if let Err(error) = &before {
                    self.report_unread_slot(error);
                }
                refresh_mutation_effect(&self.backend, &self.cache, &self.updates, &effect).await;
            }
            Err(error) => {
                self.updates.send_or_drop(WorkerUpdate::MutationFailed {
                    session,
                    error: format!("Unable to save event: {error}"),
                });
            }
        }
    }

    /// Reads the interval before an update, so that the refresh covers the slot that the event
    /// leaves.
    fn cached_interval(&self, id: Option<&str>) -> Result<Option<Interval>, String> {
        let Some(id) = id else {
            return Ok(None);
        };
        let snapshot = self
            .cache
            .load_snapshot()
            .map_err(|error| error.to_string())?;
        Ok(snapshot
            .events
            .into_iter()
            .find(|item| item.id == id)
            .map(|item| (item.start, item.end)))
    }

    /// Runs after the success update, because the success status replaces an earlier error.
    fn report_unread_slot(&self, error: &str) {
        tracing::warn!(%error, "the cache read before an event update failed");
        self.updates.send_or_drop(WorkerUpdate::Error(format!(
            "Event saved, but its old time slot stays stale until the next sync: {error}"
        )));
    }

    /// Resolves the provider target of a delete from the cache, so that the UI never sends it.
    async fn delete_cached_event(
        &self,
        id: &str,
        span: EventSpan,
    ) -> (Option<Interval>, Result<(), String>) {
        let snapshot = match self.cache.load_snapshot() {
            Ok(snapshot) => snapshot,
            Err(error) => return (None, Err(format!("local cache could not be read: {error}"))),
        };
        let selected = snapshot.events.into_iter().find(|item| item.id == id);
        let before = selected.as_ref().map(|item| (item.start, item.end));
        let target = selected.and_then(|event| {
            event.provider_id.map(|provider_id| EventMutationTarget {
                provider_id,
                calendar_id: event.calendar_id,
                occurrence_start: event.start,
            })
        });
        let result = match target {
            Some(target) => self
                .backend
                .delete_event(target, span)
                .await
                .map_err(|error| error.to_string()),
            None => Err(BackendError::Invalid(
                "event provider identity is unavailable; refresh before deleting".into(),
            )
            .to_string()),
        };
        (before, result)
    }

    /// Deletes the event and refreshes the range that it leaves.
    pub(super) async fn delete_event(
        &self,
        session: u64,
        id: String,
        span: EventSpan,
        recurrence_scope: Option<RecurrenceMutationScope>,
    ) {
        self.updates
            .send_or_drop(WorkerUpdate::MutationSaving { session });
        let (before, result) = self.delete_cached_event(&id, span).await;
        match result {
            Ok(()) => {
                if let Some(interval) = before {
                    let effect = MutationEffect::Deleted {
                        event_id: id,
                        interval,
                        recurrence_scope,
                    };
                    self.updates.send_or_drop(WorkerUpdate::MutationSucceeded {
                        session,
                        effect: effect.clone(),
                    });
                    refresh_mutation_effect(&self.backend, &self.cache, &self.updates, &effect)
                        .await;
                } else {
                    self.updates.send_or_drop(WorkerUpdate::MutationSucceeded {
                        session,
                        effect: MutationEffect::Deleted {
                            event_id: id,
                            interval: (self.now(), self.now() + SignedDuration::from_hours(24)),
                            recurrence_scope,
                        },
                    });
                }
            }
            Err(error) => {
                self.updates.send_or_drop(WorkerUpdate::MutationFailed {
                    session,
                    error: format!("Unable to delete event: {error}"),
                });
            }
        }
    }
}

/// Loads the ranges that a confirmed event change touched from the provider again.
pub(super) async fn refresh_mutation_effect(
    backend: &Arc<dyn CalendarBackend>,
    cache: &Cache,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    effect: &MutationEffect,
) {
    const MARGIN_HOURS: i64 = 24;
    let Some((refreshes, refreshes_are_covered)) = refresh_intervals(cache, updates, effect) else {
        return;
    };
    let loader = RangeLoader::new(Arc::clone(backend), cache.clone());
    for (start, end) in refreshes {
        let request = RangeRequest {
            id: 0,
            start: if refreshes_are_covered {
                start
            } else {
                start - SignedDuration::from_hours(MARGIN_HOURS)
            },
            end: if refreshes_are_covered {
                end
            } else {
                end + SignedDuration::from_hours(MARGIN_HOURS)
            },
            all_day_range: None,
            reason: RangeReason::EventKitChange,
            priority: RangePriority::Critical,
        };
        match loader.refresh_range(request).await {
            Ok(snapshot) => {
                updates.send_or_drop(WorkerUpdate::Snapshot(snapshot));
            }
            Err(error) => {
                updates.send_or_drop(WorkerUpdate::Error(format!(
                    "Event saved, but refreshing its range failed: {error}"
                )));
            }
        }
    }
}

/// Gives the intervals to refresh, and whether they are fetched ranges that need no margin.
/// A failed cache read sends the error and gives `None`.
fn refresh_intervals(
    cache: &Cache,
    updates: &mpsc::UnboundedSender<WorkerUpdate>,
    effect: &MutationEffect,
) -> Option<(Vec<Interval>, bool)> {
    let (intervals, future_start) = match effect {
        MutationEffect::Created { interval, .. } => (vec![*interval], None),
        MutationEffect::Deleted {
            interval,
            recurrence_scope,
            ..
        } => (
            vec![*interval],
            (*recurrence_scope == Some(RecurrenceMutationScope::FutureEvents))
                .then_some(interval.0),
        ),
        MutationEffect::Updated {
            before_interval,
            after_interval,
            recurrence_scope,
            ..
        } => (
            vec![*before_interval, *after_interval],
            (*recurrence_scope == Some(RecurrenceMutationScope::FutureEvents))
                .then_some(before_interval.0),
        ),
    };
    // A plain or a ThisEvent change refreshes its intervals with a margin. A FutureEvents
    // change refreshes the fetched ranges after its start without a margin. A margin in their
    // gaps marks unloaded time as fetched. Without a fetched range after the start, it
    // refreshes its intervals with the margin.
    let Some(start) = future_start else {
        return Some((intervals, false));
    };
    match cache.fetched_ranges_from(start) {
        Ok(covered) if !covered.is_empty() => Some((
            covered
                .into_iter()
                .map(|range| (range.start, range.end))
                .collect(),
            true,
        )),
        Ok(_) => Some((intervals, false)),
        Err(error) => {
            updates.send_or_drop(WorkerUpdate::Error(format!(
                "Event saved, but reading loaded future coverage failed: {error}"
            )));
            None
        }
    }
}
