//! An in-memory calendar backend with demo data for `--mock` and the tests.

mod calendar_backend;
mod seed;
#[cfg(test)]
mod tests;

use super::BackendState;
use crate::channel::SendOrDrop as _;
use crate::model::{CalendarInfo, Event, EventSpan, EventTimeInput, EventTimeMutation};
use jiff::{ZonedDateTime, civil::Date, tz::TimeZone};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use tokio::sync::broadcast;

/// A calendar backend that keeps its calendars and events in memory and never touches `EventKit`.
#[derive(Clone, Debug)]
pub struct MockBackend {
    store: Arc<Mutex<Store>>,
    changes: broadcast::Sender<()>,
    states: broadcast::Sender<BackendState>,
}

#[derive(Debug)]
struct Store {
    calendars: Vec<CalendarInfo>,
    events: Vec<Event>,
    /// The counter of new event IDs. It lives in the shared store, so clones never repeat an ID.
    next_event_number: u64,
    last_created_time: Option<EventTimeInput>,
    last_updated_time: Option<EventTimeInput>,
    last_update_time_mutation: Option<EventTimeMutation>,
    last_update_span: Option<EventSpan>,
    last_delete_span: Option<EventSpan>,
}

impl Default for MockBackend {
    fn default() -> Self {
        Self::seeded()
    }
}

impl MockBackend {
    /// The demo data around the current local date.
    pub fn seeded() -> Self {
        Self::seeded_at(ZonedDateTime::now().date())
    }

    /// Seeds the timed events around `today`, so snapshot tests do not depend on the date.
    pub fn seeded_at(today: Date) -> Self {
        Self::seeded_at_in(&TimeZone::system(), today)
    }

    /// Seeds the timed events at wall-clock times of `zone`. A fixed app clock in the same zone
    /// then shows the same hours on every machine.
    pub fn seeded_at_in(zone: &TimeZone, today: Date) -> Self {
        Self::with_data(seed::seed_calendars(), seed::seed_events(zone, today))
    }

    /// A connected backend without calendars or events.
    pub fn empty() -> Self {
        Self::with_data(vec![], vec![])
    }

    /// A connected backend that holds `calendars` and `events`.
    fn with_data(calendars: Vec<CalendarInfo>, events: Vec<Event>) -> Self {
        let (changes, _) = broadcast::channel(32);
        let (states, _) = broadcast::channel(1);
        states.send_or_drop(BackendState::Connected);
        Self {
            store: Arc::new(Mutex::new(Store {
                calendars,
                events,
                next_event_number: 0,
                last_created_time: None,
                last_updated_time: None,
                last_update_time_mutation: None,
                last_update_span: None,
                last_delete_span: None,
            })),
            changes,
            states,
        }
    }

    /// Locks the store. Every holder leaves complete fixture data, so a poisoned lock stays usable.
    fn lock_store(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The span of the last update request, for tests of the recurring scope.
    pub fn last_update_span(&self) -> Option<EventSpan> {
        self.lock_store().last_update_span
    }

    /// The span of the last delete request, for tests of the recurring scope.
    pub fn last_delete_span(&self) -> Option<EventSpan> {
        self.lock_store().last_delete_span
    }

    /// The time input of the last create request.
    #[cfg(test)]
    pub fn last_created_time(&self) -> Option<EventTimeInput> {
        self.lock_store().last_created_time.clone()
    }

    /// The time input of the last update request.
    #[cfg(test)]
    pub fn last_updated_time(&self) -> Option<EventTimeInput> {
        self.lock_store().last_updated_time.clone()
    }

    /// The time mutation of the last update request.
    #[cfg(test)]
    pub fn last_update_time_mutation(&self) -> Option<EventTimeMutation> {
        self.lock_store().last_update_time_mutation.clone()
    }

    /// Replaces all events without a change notification.
    #[cfg(test)]
    pub fn set_events_for_test(&self, events: Vec<Event>) {
        self.lock_store().events = events;
    }

    /// Sends a change notification without a change.
    #[cfg(test)]
    pub fn notify_change_for_test(&self) {
        self.changes.send_or_drop(());
    }
}
