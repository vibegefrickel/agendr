//! The `CalendarBackend` that talks to the Swift helper `agendr-service` over newline-delimited
//! JSON (`docs/ipc.md`).

mod connection;
mod protocol;
mod request;
mod service_path;

pub use service_path::{resolve_service, service_search_paths};

use super::{BackendError, BackendState, CalendarBackend, ProtocolError};
use crate::channel::SendOrDrop as _;
use crate::model::{
    AlarmMutation, AuthorizationStatus, CalendarCapabilities, CalendarError, CalendarInfo,
    CalendarSource, CreateCalendarRequest, CreateCalendarResponse, DeleteCalendarRequest,
    DeleteCalendarResponse, Event, EventDraft, EventSpan, EventTimeMutation, InvitationResponse,
    RenameCalendarRequest, RenameCalendarResponse, SetCalendarColorRequest,
    SetCalendarColorResponse, instant,
};
use async_trait::async_trait;
use connection::{ConnectionResources, Pending};
use jiff::Timestamp;
use protocol::{create_event_payload, legacy_update_event_payload};
use serde_json::json;
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64},
    },
};
use tokio::sync::{Mutex, broadcast, mpsc};

/// The protocol version in each line. A change also changes `protocolVersion` in the helper and
/// `docs/ipc.md`.
pub const IPC_PROTOCOL_VERSION: u64 = 3;

/// The client of the helper process. It restarts the helper after an exit.
pub struct EventKitBackend {
    resources: Arc<ConnectionResources>,
    pending: Arc<Mutex<Pending>>,
    sequence: AtomicU64,
    consecutive_timeouts: AtomicU64,
    /// Lets a test shorten the reply timeout, so that a timeout test ends fast.
    #[cfg(test)]
    request_timeout: Option<std::time::Duration>,
}

impl std::fmt::Debug for EventKitBackend {
    /// Shows the request counters only: the helper process and the pending replies have no `Debug`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EventKitBackend")
            .field("sequence", &self.sequence)
            .field("consecutive_timeouts", &self.consecutive_timeouts)
            .finish_non_exhaustive()
    }
}

impl EventKitBackend {
    /// Finds and starts the helper. The error names each searched path.
    pub async fn connect(configured_path: Option<&Path>) -> Result<Self, BackendError> {
        let service = resolve_service(configured_path).ok_or_else(|| {
            let searched = service_search_paths(configured_path)
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            BackendError::Unavailable(format!(
                "agendr-service not found; searched {searched}; run `just build` or set service_path in config.toml"
            ))
        })?;
        let pending: Arc<Mutex<Pending>> = Arc::new(Mutex::new(HashMap::new()));
        let (changes, _) = broadcast::channel(32);
        let (states, _) = broadcast::channel(16);
        let (reconnect, reconnect_rx) = mpsc::channel(1);
        let resources = Arc::new(ConnectionResources {
            service,
            writer: Arc::new(Mutex::new(None)),
            child: Arc::new(Mutex::new(None)),
            pending: Arc::clone(&pending),
            changes,
            states,
            reconnect,
            spawn_lock: Mutex::new(()),
            answered: AtomicBool::new(false),
            mismatch: Mutex::new(None),
        });
        Self::start_connection(&resources).await?;
        Self::spawn_reconnect_supervisor(Arc::downgrade(&resources), reconnect_rx);
        Ok(Self {
            resources,
            pending,
            sequence: AtomicU64::new(1),
            consecutive_timeouts: AtomicU64::new(0),
            #[cfg(test)]
            request_timeout: None,
        })
    }

    /// Drops the helper and asks for a restart. After a version mismatch the connection stays
    /// closed.
    async fn disconnect(&self) {
        if self.resources.mismatch.lock().await.is_some() {
            return;
        }
        *self.resources.writer.lock().await = None;
        *self.resources.child.lock().await = None;
        self.resources
            .states
            .send_or_drop(BackendState::Disconnected);
        self.resources.reconnect.send_or_drop(());
    }
}

#[async_trait]
impl CalendarBackend for EventKitBackend {
    async fn authorization_status(&self) -> Result<AuthorizationStatus, BackendError> {
        self.call("authorizationStatus", json!({})).await
    }

    async fn request_access(&self) -> Result<AuthorizationStatus, BackendError> {
        self.call("requestAccess", json!({})).await
    }

    async fn calendars(&self) -> Result<Vec<CalendarInfo>, BackendError> {
        self.call("listCalendars", json!({})).await
    }
    async fn calendar_capabilities(&self) -> Result<CalendarCapabilities, BackendError> {
        self.call_calendar("calendar.capabilities", json!({})).await
    }
    async fn calendar_sources(&self) -> Result<Vec<CalendarSource>, BackendError> {
        self.call_calendar("calendar.sources", json!({})).await
    }
    async fn create_calendar(
        &self,
        request: CreateCalendarRequest,
    ) -> Result<CreateCalendarResponse, BackendError> {
        self.call_calendar("calendar.create", json!({ "calendar": request }))
            .await
    }
    async fn rename_calendar(
        &self,
        request: RenameCalendarRequest,
    ) -> Result<RenameCalendarResponse, BackendError> {
        self.call_calendar("calendar.rename", json!({ "calendar": request }))
            .await
    }
    async fn set_calendar_color(
        &self,
        request: SetCalendarColorRequest,
    ) -> Result<SetCalendarColorResponse, BackendError> {
        self.call_calendar("calendar.setColor", json!({ "calendar": request }))
            .await
    }
    async fn delete_calendar(
        &self,
        request: DeleteCalendarRequest,
    ) -> Result<DeleteCalendarResponse, BackendError> {
        self.call_calendar("calendar.delete", json!({ "calendar": request }))
            .await
    }

    async fn events(
        &self,
        start: Timestamp,
        end: Timestamp,
        calendar_ids: &[String],
    ) -> Result<Vec<Event>, BackendError> {
        self.call(
            "fetchEvents",
            json!({ "start": instant::wire(start), "end": instant::wire(end), "calendarIds": calendar_ids }),
        )
        .await
    }

    async fn fetch_events(
        &self,
        request: crate::model::FetchRequest,
        calendar_ids: &[String],
    ) -> Result<Vec<Event>, BackendError> {
        // The helper reads `start` and `end`. `fetchRequest` also carries the calendar dates,
        // and no time zone converts one range into the other.
        self.call(
            "fetchEvents",
            json!({
                "start": request.instant_range.start,
                "end": request.instant_range.end,
                "calendarIds": calendar_ids,
                "fetchRequest": request,
            }),
        )
        .await
    }

    async fn create_event(&self, event: EventDraft) -> Result<Event, BackendError> {
        self.call(
            "createEvent",
            json!({ "event": create_event_payload(&event)? }),
        )
        .await
    }

    async fn update_event(
        &self,
        event: EventDraft,
        span: EventSpan,
        alarms: AlarmMutation,
        time_mutation: EventTimeMutation,
    ) -> Result<Event, BackendError> {
        self.call(
            "updateEvent",
            json!({ "event": legacy_update_event_payload(&event)?, "span": span, "alarmMutation": alarms, "timeMutation": time_mutation }),
        )
        .await
    }

    async fn delete_event(
        &self,
        target: crate::model::EventMutationTarget,
        span: EventSpan,
    ) -> Result<(), BackendError> {
        self.call("deleteEvent", json!({ "id": target.provider_id, "calendarId": target.calendar_id, "occurrenceStart": target.occurrence_start, "span": span }))
            .await
    }

    async fn respond_to_invitation(
        &self,
        id: &str,
        response: InvitationResponse,
    ) -> Result<(), BackendError> {
        self.call(
            "respondInvitation",
            json!({ "id": id, "response": response }),
        )
        .await
    }

    fn subscribe_changes(&self) -> broadcast::Receiver<()> {
        self.resources.changes.subscribe()
    }

    fn subscribe_backend_state(&self) -> broadcast::Receiver<BackendState> {
        self.resources.states.subscribe()
    }
}

#[cfg(test)]
mod tests;
