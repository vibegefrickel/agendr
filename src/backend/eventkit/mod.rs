//! The `CalendarBackend` that talks to the Swift helper `agendr-service` over newline-delimited
//! JSON (`docs/ipc.md`).

mod connection;
mod protocol;
mod service_path;

pub use service_path::{resolve_service, service_search_paths};

use super::{BackendError, BackendState, CalendarBackend};
use crate::channel::SendOrDrop as _;
use crate::model::{
    AlarmMutation, AuthorizationStatus, CalendarCapabilities, CalendarError, CalendarInfo,
    CalendarSource, CreateCalendarRequest, CreateCalendarResponse, DeleteCalendarRequest,
    DeleteCalendarResponse, Event, EventDraft, EventSpan, EventTimeMutation, InvitationResponse,
    RenameCalendarRequest, RenameCalendarResponse, SetCalendarColorRequest,
    SetCalendarColorResponse,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use connection::{ConnectionResources, Pending};
use protocol::{create_event_payload, legacy_update_event_payload};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use tokio::{
    io::AsyncWriteExt,
    sync::{Mutex, broadcast, mpsc, oneshot},
};

/// The protocol version in each line. A change also changes `protocolVersion` in the helper and
/// `docs/ipc.md`.
pub const IPC_PROTOCOL_VERSION: u64 = 2;

/// The time that the helper waits for an answer to the permission dialog (`requestAccess` in
/// `CalendarAccess.swift`).
const HELPER_PERMISSION_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// Gives the time to wait for a reply. The permission dialog waits for the user, so its request
/// waits longer than the helper. Then the helper reports the timeout, not the client.
fn response_timeout(method: &str) -> std::time::Duration {
    if method == "requestAccess" {
        HELPER_PERMISSION_WAIT + std::time::Duration::from_secs(15)
    } else {
        std::time::Duration::from_secs(30)
    }
}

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

    /// Calls a `calendar.*` method, where the helper code `unsupported` is a calendar-domain error.
    async fn call_calendar<T: DeserializeOwned>(
        &self,
        method: &str,
        params: Value,
    ) -> Result<T, BackendError> {
        self.call(method, params)
            .await
            .map_err(|error| match error {
                BackendError::Unsupported(_) => BackendError::Calendar(CalendarError::Unsupported),
                other => other,
            })
    }

    /// Sends one request and converts the reply into `T`.
    async fn call<T: DeserializeOwned>(
        &self,
        method: &str,
        params: Value,
    ) -> Result<T, BackendError> {
        let value = self.call_value(method, params).await?;
        serde_json::from_value(value)
            .map_err(|error| BackendError::Invalid(format!("{method} response: {error}")))
    }

    /// Holds the one copy of the request path for all return types. Three timeouts in a row
    /// restart the helper.
    async fn call_value(&self, method: &str, params: Value) -> Result<Value, BackendError> {
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        let request = serde_json::to_vec(&json!({ "protocol": IPC_PROTOCOL_VERSION, "id": id, "method": method, "params": params }))
            .map_err(|error| BackendError::Invalid(error.to_string()))?;
        let (send, receive) = oneshot::channel();
        self.pending.lock().await.insert(id, send);
        // The reader records a mismatch before it clears the writer. A write in between gets
        // no reply, so the call fails here. A mismatch after this check drains the call.
        let mismatch = *self.resources.mismatch.lock().await;
        if let Some(error) = mismatch {
            self.pending.lock().await.remove(&id);
            return Err(BackendError::Protocol(error));
        }
        let write_result = {
            let mut guard = self.resources.writer.lock().await;
            let Some(writer) = guard.as_mut() else {
                drop(guard);
                self.pending.lock().await.remove(&id);
                let mismatch = *self.resources.mismatch.lock().await;
                if let Some(error) = mismatch {
                    return Err(BackendError::Protocol(error));
                }
                self.resources.reconnect.send_or_drop(());
                return Err(BackendError::Unavailable(
                    "calendar service is reconnecting".into(),
                ));
            };
            if let Err(error) = writer.write_all(&request).await {
                Err(error.to_string())
            } else if let Err(error) = writer.write_all(b"\n").await {
                Err(error.to_string())
            } else if let Err(error) = writer.flush().await {
                Err(error.to_string())
            } else {
                Ok(())
            }
        };
        if let Err(error) = write_result {
            self.pending.lock().await.remove(&id);
            self.disconnect().await;
            return Err(BackendError::Unavailable(error));
        }
        #[cfg(test)]
        let timeout = self
            .request_timeout
            .unwrap_or_else(|| response_timeout(method));
        #[cfg(not(test))]
        let timeout = response_timeout(method);
        match tokio::time::timeout(timeout, receive).await {
            Ok(Ok(result)) => {
                self.consecutive_timeouts.store(0, Ordering::Relaxed);
                if matches!(
                    &result,
                    Err(BackendError::PermissionDenied
                        | BackendError::Calendar(CalendarError::PermissionDenied))
                ) {
                    self.resources
                        .states
                        .send_or_drop(BackendState::PermissionDenied);
                }
                result
            }
            Ok(Err(_)) => {
                self.pending.lock().await.remove(&id);
                Err(BackendError::Unavailable(
                    "calendar service disconnected".into(),
                ))
            }
            Err(_) => {
                self.pending.lock().await.remove(&id);
                if self.consecutive_timeouts.fetch_add(1, Ordering::Relaxed) + 1 >= 3 {
                    self.disconnect().await;
                }
                Err(BackendError::Timeout(method.into()))
            }
        }
    }

    /// Counts the calls that wait for a reply, for the tests of the cleanup.
    pub async fn pending_request_count(&self) -> usize {
        self.pending.lock().await.len()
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
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        calendar_ids: &[String],
    ) -> Result<Vec<Event>, BackendError> {
        self.call(
            "fetchEvents",
            json!({ "start": start, "end": end, "calendarIds": calendar_ids }),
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
