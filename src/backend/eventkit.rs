use super::{BackendError, BackendState, CalendarBackend, ProtocolError};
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
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    process::{Child, ChildStdin, Command},
    sync::{Mutex, broadcast, mpsc, oneshot},
};

type Pending = HashMap<u64, oneshot::Sender<Result<Value, BackendError>>>;
pub const IPC_PROTOCOL_VERSION: u64 = 2;

/// The time that the helper waits for an answer to the permission dialog (`requestAccess` in
/// `main.swift`).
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

enum IncomingMessage {
    StoreChanged,
    Response {
        id: u64,
        result: Result<Value, BackendError>,
    },
}

/// Hand a reply to the caller that waits for it.
#[expect(
    clippy::let_underscore_must_use,
    reason = "the caller stopped waiting for this reply"
)]
fn reply(
    sender: oneshot::Sender<Result<Value, BackendError>>,
    result: Result<Value, BackendError>,
) {
    let _ = sender.send(result);
}

fn decode_message(line: &str) -> Result<IncomingMessage, ProtocolError> {
    #[expect(
        clippy::map_err_ignore,
        reason = "a ProtocolError never carries helper output"
    )]
    let message = serde_json::from_str::<Value>(line).map_err(|_| ProtocolError::MalformedJson)?;
    let object = message
        .as_object()
        .ok_or(ProtocolError::UnknownMessageSchema)?;
    let protocol = object
        .get("protocol")
        .and_then(Value::as_u64)
        .ok_or(ProtocolError::UnknownMessageSchema)?;
    if protocol != IPC_PROTOCOL_VERSION {
        return Err(ProtocolError::VersionMismatch {
            expected: IPC_PROTOCOL_VERSION,
            received: Some(protocol),
        });
    }
    if let Some(notification) = object.get("notification") {
        if notification.as_str() == Some("storeChanged")
            && !object.contains_key("id")
            && !object.contains_key("result")
            && !object.contains_key("error")
        {
            return Ok(IncomingMessage::StoreChanged);
        }
        return Err(ProtocolError::UnknownMessageSchema);
    }

    let id = object
        .get("id")
        .and_then(Value::as_u64)
        .ok_or(ProtocolError::UnknownMessageSchema)?;
    let has_result = object.contains_key("result");
    let has_error = object.contains_key("error");
    if has_result == has_error {
        return Err(ProtocolError::UnknownMessageSchema);
    }
    let result = if has_result {
        Ok(object.get("result").cloned().unwrap_or(Value::Null))
    } else {
        let error = object
            .get("error")
            .and_then(Value::as_object)
            .ok_or(ProtocolError::UnknownMessageSchema)?;
        let code = error
            .get("code")
            .and_then(Value::as_str)
            .ok_or(ProtocolError::UnknownMessageSchema)?;
        let text = error
            .get("message")
            .map(|message| message.as_str().ok_or(ProtocolError::UnknownMessageSchema))
            .transpose()?
            .unwrap_or("unknown error")
            .to_owned();
        // The event methods and the `calendar.*` methods both send `unsupported`. The decoder
        // keeps the helper message here, and `call_calendar` gives the calendar meaning.
        let calendar_error = match code {
            "unsupported" => None,
            _ => serde_json::from_value::<CalendarError>(Value::String(code.to_owned())).ok(),
        };
        Err(match calendar_error {
            Some(error) => BackendError::Calendar(error),
            None => match code {
                "permissionDenied" => BackendError::PermissionDenied,
                "notFound" => BackendError::NotFound(text),
                "unsupported" => BackendError::Unsupported(text),
                "invalid" | "invalidAlarm" => BackendError::Invalid(text),
                _ => BackendError::Service(text),
            },
        })
    };
    Ok(IncomingMessage::Response { id, result })
}

fn repeatable_connection_error(error: &BackendError) -> BackendError {
    match error {
        BackendError::HelperExited => BackendError::HelperExited,
        BackendError::Protocol(error) => BackendError::Protocol(*error),
        BackendError::Unavailable(error) => BackendError::Unavailable(error.clone()),
        _ => unreachable!("reader terminal errors are connection-level only"),
    }
}

struct ConnectionResources {
    service: PathBuf,
    writer: Arc<Mutex<Option<ChildStdin>>>,
    child: Arc<Mutex<Option<Child>>>,
    pending: Arc<Mutex<Pending>>,
    changes: broadcast::Sender<()>,
    states: broadcast::Sender<BackendState>,
    reconnect: mpsc::Sender<()>,
    spawn_lock: Mutex<()>,
    /// Tells if the current helper sent a message. A helper that dies before its first message
    /// keeps the restart delay growing.
    answered: AtomicBool,
    /// Holds the version mismatch of a helper. A new start of the same helper gives the same
    /// mismatch, so carl does not start it again.
    mismatch: Mutex<Option<ProtocolError>>,
}

pub struct EventKitBackend {
    resources: Arc<ConnectionResources>,
    pending: Arc<Mutex<Pending>>,
    sequence: AtomicU64,
    consecutive_timeouts: AtomicU64,
}

impl EventKitBackend {
    pub async fn connect(configured_path: Option<&Path>) -> Result<Self, BackendError> {
        let service = resolve_service(configured_path).ok_or_else(|| {
            let searched = service_search_paths(configured_path)
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            BackendError::Unavailable(format!(
                "carl-service not found; searched {searched}; run `just build` or set service_path in config.toml"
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
        Self::spawn_reconnect_supervisor(Arc::clone(&resources), reconnect_rx);
        Ok(Self {
            resources,
            pending,
            sequence: AtomicU64::new(1),
            consecutive_timeouts: AtomicU64::new(0),
        })
    }

    fn spawn_reconnect_supervisor(
        resources: Arc<ConnectionResources>,
        mut requests: mpsc::Receiver<()>,
    ) {
        tokio::spawn(async move {
            const BACKOFF: [u64; 5] = [1, 2, 5, 10, 30];
            let mut attempt = 0;
            while requests.recv().await.is_some() {
                // A request of a caller can come after the reconnect succeeded. A request is
                // never dropped here, because a helper that exits at once sends its request
                // directly after the start.
                let connected = resources.writer.lock().await.is_some();
                let mismatch = resources.mismatch.lock().await.is_some();
                if connected || mismatch {
                    continue;
                }
                // Only a helper that answered resets the backoff. A spawn alone is no proof
                // that the helper works.
                if resources.answered.load(Ordering::Relaxed) {
                    attempt = 0;
                }
                loop {
                    resources.states.send_or_drop(BackendState::Restarting);
                    tokio::time::sleep(std::time::Duration::from_secs(BACKOFF[attempt])).await;
                    attempt = (attempt + 1).min(BACKOFF.len() - 1);
                    if matches!(Self::start_connection(&resources).await, Ok(())) {
                        break;
                    }
                    resources.states.send_or_drop(BackendState::Disconnected);
                }
            }
        });
    }

    async fn start_connection(resources: &Arc<ConnectionResources>) -> Result<(), BackendError> {
        let _guard = resources.spawn_lock.lock().await;
        if resources.writer.lock().await.is_some() {
            return Ok(());
        }
        let mut child = Command::new(&resources.service)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| {
                BackendError::Unavailable(format!("starting {}: {e}", resources.service.display()))
            })?;
        if tracing::enabled!(tracing::Level::DEBUG) {
            let metadata = std::fs::metadata(&resources.service).ok();
            let modified = metadata
                .and_then(|value| value.modified().ok())
                .and_then(|value| value.duration_since(std::time::UNIX_EPOCH).ok())
                .map_or_else(|| "unavailable".into(), |value| value.as_secs().to_string());
            tracing::debug!(
                path = %resources.service.display(),
                mtime_unix = %modified,
                parent_pid = std::process::id(),
                child_pid = child.id().unwrap_or(0),
                protocol = IPC_PROTOCOL_VERSION,
                "helper started"
            );
        }
        let writer = child
            .stdin
            .take()
            .ok_or_else(|| BackendError::Unavailable("service stdin unavailable".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| BackendError::Unavailable("service stdout unavailable".into()))?;
        resources.answered.store(false, Ordering::Relaxed);
        *resources.writer.lock().await = Some(writer);
        *resources.child.lock().await = Some(child);
        let reader_resources = Arc::clone(resources);
        tokio::spawn(async move {
            let mut lines = BufReader::new(stdout).lines();
            let terminal_error = loop {
                match lines.next_line().await {
                    Ok(Some(line)) => {
                        let message = match decode_message(&line) {
                            Ok(message) => message,
                            Err(error) => break BackendError::Protocol(error),
                        };
                        reader_resources.answered.store(true, Ordering::Relaxed);
                        match message {
                            IncomingMessage::StoreChanged => {
                                reader_resources.changes.send_or_drop(());
                            }
                            IncomingMessage::Response { id, result } => {
                                let sender = reader_resources.pending.lock().await.remove(&id);
                                if let Some(sender) = sender {
                                    reply(sender, result);
                                }
                            }
                        }
                    }
                    Ok(None) => break BackendError::HelperExited,
                    Err(error) => break BackendError::Unavailable(error.to_string()),
                }
            };
            let mismatch = match terminal_error {
                BackendError::Protocol(error @ ProtocolError::VersionMismatch { .. }) => {
                    *reader_resources.mismatch.lock().await = Some(error);
                    true
                }
                _ => false,
            };
            let mut waiting = reader_resources.pending.lock().await;
            #[expect(
                clippy::iter_over_hash_type,
                reason = "each caller has its own reply channel; the order of the replies is not visible"
            )]
            for (_, sender) in waiting.drain() {
                reply(sender, Err(repeatable_connection_error(&terminal_error)));
            }
            drop(waiting);
            *reader_resources.writer.lock().await = None;
            *reader_resources.child.lock().await = None;
            // A restart does not repair a version mismatch, so the mismatch stays the last state.
            if mismatch {
                reader_resources
                    .states
                    .send_or_drop(BackendState::ProtocolMismatch);
                return;
            }
            reader_resources
                .states
                .send_or_drop(BackendState::Disconnected);
            reader_resources.reconnect.send_or_drop(());
        });
        resources.states.send_or_drop(BackendState::Connected);
        Ok(())
    }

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

    async fn call<T: DeserializeOwned>(
        &self,
        method: &str,
        params: Value,
    ) -> Result<T, BackendError> {
        let id = self.sequence.fetch_add(1, Ordering::Relaxed);
        let request = serde_json::to_vec(&json!({ "protocol": IPC_PROTOCOL_VERSION, "id": id, "method": method, "params": params }))
            .map_err(|e| BackendError::Invalid(e.to_string()))?;
        let (send, receive) = oneshot::channel();
        self.pending.lock().await.insert(id, send);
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
        let value = match tokio::time::timeout(response_timeout(method), receive).await {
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
                result?
            }
            Ok(Err(_)) => {
                self.pending.lock().await.remove(&id);
                return Err(BackendError::Unavailable(
                    "calendar service disconnected".into(),
                ));
            }
            Err(_) => {
                self.pending.lock().await.remove(&id);
                if self.consecutive_timeouts.fetch_add(1, Ordering::Relaxed) + 1 >= 3 {
                    self.disconnect().await;
                }
                return Err(BackendError::Timeout(method.into()));
            }
        };
        serde_json::from_value(value)
            .map_err(|e| BackendError::Invalid(format!("{method} response: {e}")))
    }

    pub async fn pending_request_count(&self) -> usize {
        self.pending.lock().await.len()
    }
}

/// `EventDraft` always serializes as an object; this error only guards the invariant.
fn draft_not_an_object() -> BackendError {
    BackendError::Invalid("event draft did not serialize as a JSON object".into())
}

/// Explicit create DTO for the v2 provider boundary. `AllDay` carries only
/// floating date identity; it is never projected to a Rust UTC midnight.
fn create_event_payload(event: &EventDraft) -> Result<Value, BackendError> {
    let time = match &event.time {
        crate::model::EventTimeInput::Timed { start, end } if end > start => {
            json!({ "kind": "timed", "start": start, "end": end })
        }
        crate::model::EventTimeInput::AllDay {
            start_date,
            end_date_exclusive,
        } if end_date_exclusive > start_date => {
            json!({ "kind": "allDay", "startDate": start_date, "endDateExclusive": end_date_exclusive })
        }
        crate::model::EventTimeInput::LegacyAllDayUnknown { .. } => {
            return Err(BackendError::Invalid(
                "legacy all-day drafts cannot be created without floating date identity".into(),
            ));
        }
        _ => return Err(BackendError::Invalid("invalid event time range".into())),
    };
    let mut payload =
        serde_json::to_value(event).map_err(|error| BackendError::Invalid(error.to_string()))?;
    payload
        .as_object_mut()
        .ok_or_else(draft_not_an_object)?
        .insert("time".into(), time);
    Ok(payload)
}

/// Compatibility provider boundary for the already-established update
/// contract. Create operations must use `create_event_payload` above.
fn legacy_update_event_payload(event: &EventDraft) -> Result<Value, BackendError> {
    let (start, end, all_day) = match &event.time {
        crate::model::EventTimeInput::Timed { start, end } => (*start, *end, false),
        crate::model::EventTimeInput::LegacyAllDayUnknown { start, end } => (*start, *end, true),
        crate::model::EventTimeInput::AllDay { .. } => {
            return Err(BackendError::Invalid(
                "typed all-day update must use timeMutation".into(),
            ));
        }
    };
    let mut payload =
        serde_json::to_value(event).map_err(|error| BackendError::Invalid(error.to_string()))?;
    let object = payload.as_object_mut().ok_or_else(draft_not_an_object)?;
    object.remove("time");
    object.insert("start".into(), json!(start));
    object.insert("end".into(), json!(end));
    object.insert("allDay".into(), json!(all_day));
    Ok(payload)
}

fn installed_service_path(executable: &Path) -> Option<PathBuf> {
    executable
        .parent()
        .and_then(Path::parent)
        .map(|prefix| prefix.join("libexec/carl/carl-service"))
}

fn sibling_development_service_path(executable: &Path) -> Option<PathBuf> {
    executable
        .parent()
        .map(|parent| parent.join("carl-service"))
}

/// Ordered helper locations used by both connection and diagnostics. Keeping
/// this list authoritative means a broken packaged install reports the exact
/// runtime-relative path it expected, rather than a generic "not found".
pub fn service_search_paths(configured: Option<&Path>) -> Vec<PathBuf> {
    [
        configured.map(Path::to_path_buf),
        std::env::var_os("CARL_SERVICE").map(PathBuf::from),
        std::env::current_exe()
            .ok()
            .and_then(|executable| installed_service_path(&executable)),
        // `just build` stages the development helper beside the Rust release
        // binary. This keeps `target/release/carl` runnable from any
        // working directory without affecting the installed libexec layout.
        std::env::current_exe()
            .ok()
            .and_then(|executable| sibling_development_service_path(&executable)),
        // Development fallback only: installed builds must use libexec above.
        Some(PathBuf::from(
            "macos-calendar-service/.build/release/carl-service",
        )),
        Some(PathBuf::from(
            "macos-calendar-service/.build/debug/carl-service",
        )),
    ]
    .into_iter()
    .flatten()
    .collect()
}

pub fn resolve_service(configured: Option<&Path>) -> Option<PathBuf> {
    service_search_paths(configured)
        .into_iter()
        .find(|path| path.is_file())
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
        // Keep the established fields until the helper adopts its additive
        // calendar-date predicate. `fetchRequest` makes the distinct intent
        // explicit without treating either range as a timezone conversion.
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
mod tests {
    use super::*;
    #[cfg(unix)]
    use std::{fs, os::unix::fs::PermissionsExt};

    #[cfg(unix)]
    fn helper_script(body: &str) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        fs::write(file.path(), format!("#!/bin/sh\n{body}\n")).unwrap();
        let mut permissions = fs::metadata(file.path()).unwrap().permissions();
        permissions.set_mode(0o700);
        fs::set_permissions(file.path(), permissions).unwrap();
        file
    }

    #[cfg(unix)]
    fn helper_with_one_fault(directory: &tempfile::TempDir, faulty_response: &str) -> PathBuf {
        let helper = directory.path().join("helper");
        let state = directory.path().join("fault-sent");
        fs::write(
            &helper,
            format!(
                "#!/bin/sh\nstate={state:?}\nIFS= read -r _line\nif [ -f \"$state\" ]; then\n  printf '%s\\n' '{{\"protocol\":2,\"id\":1,\"result\":[]}}'\nelse\n  : > \"$state\"\n  printf '%s\\n' '{faulty_response}'\nfi\n",
                state = state.display().to_string(),
            ),
        )
        .unwrap();
        let mut permissions = fs::metadata(&helper).unwrap().permissions();
        permissions.set_mode(0o700);
        fs::set_permissions(&helper, permissions).unwrap();
        helper
    }

    #[cfg(unix)]
    async fn wait_for_reconnect(states: &mut broadcast::Receiver<BackendState>) {
        for _ in 0..4 {
            if tokio::time::timeout(std::time::Duration::from_secs(3), states.recv())
                .await
                .unwrap()
                .unwrap()
                == BackendState::Connected
            {
                return;
            }
        }
        panic!("helper did not reconnect");
    }

    #[test]
    fn explicit_helper_path_wins_when_present() {
        let temp = tempfile::NamedTempFile::new().unwrap();
        assert_eq!(
            resolve_service(Some(temp.path())),
            Some(temp.path().to_path_buf())
        );
    }

    #[test]
    fn homebrew_style_runtime_layout_resolves_to_the_sibling_libexec_helper() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("bin/carl");
        let helper = root.path().join("libexec/carl/carl-service");
        fs::create_dir_all(executable.parent().unwrap()).unwrap();
        fs::create_dir_all(helper.parent().unwrap()).unwrap();
        fs::write(&executable, "binary").unwrap();
        fs::write(&helper, "helper").unwrap();

        assert_eq!(installed_service_path(&executable), Some(helper));
    }

    #[test]
    fn make_build_layout_resolves_to_the_release_binary_sibling_helper() {
        let root = tempfile::tempdir().unwrap();
        let executable = root.path().join("target/release/carl");
        let helper = root.path().join("target/release/carl-service");
        fs::create_dir_all(executable.parent().unwrap()).unwrap();
        fs::write(&executable, "binary").unwrap();
        fs::write(&helper, "helper").unwrap();

        assert_eq!(sibling_development_service_path(&executable), Some(helper));
    }

    #[test]
    fn helper_search_paths_preserve_an_explicit_missing_path_for_diagnostics() {
        let configured = PathBuf::from("/missing/carl-service");
        let paths = service_search_paths(Some(&configured));
        assert_eq!(paths.first(), Some(&configured));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn crashed_request_drains_pending_and_restarts_the_helper() {
        let helper = helper_script("IFS= read -r _line\nexit 0");
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let mut states = backend.subscribe_backend_state();

        let result = backend.calendars().await;
        assert!(matches!(result, Err(BackendError::HelperExited)));
        assert_eq!(backend.pending_request_count().await, 0);

        let mut observed = Vec::new();
        while observed.len() < 3 {
            observed.push(
                tokio::time::timeout(std::time::Duration::from_secs(3), states.recv())
                    .await
                    .unwrap()
                    .unwrap(),
            );
        }
        assert!(observed.contains(&BackendState::Disconnected));
        assert!(observed.contains(&BackendState::Restarting));
        assert!(observed.contains(&BackendState::Connected));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn malformed_json_fails_immediately_and_the_helper_recovers() {
        let directory = tempfile::tempdir().unwrap();
        let helper = helper_with_one_fault(&directory, "not json");
        let backend = EventKitBackend::connect(Some(&helper)).await.unwrap();
        let mut states = backend.subscribe_backend_state();

        assert!(matches!(
            backend.calendars().await,
            Err(BackendError::Protocol(ProtocolError::MalformedJson))
        ));
        assert_eq!(backend.pending_request_count().await, 0);
        wait_for_reconnect(&mut states).await;
        assert_eq!(backend.pending_request_count().await, 0);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn unknown_message_schema_fails_immediately_and_the_helper_recovers() {
        let directory = tempfile::tempdir().unwrap();
        let helper = helper_with_one_fault(&directory, "{\"protocol\":2,\"id\":1}");
        let backend = EventKitBackend::connect(Some(&helper)).await.unwrap();
        let mut states = backend.subscribe_backend_state();

        assert!(matches!(
            backend.calendars().await,
            Err(BackendError::Protocol(ProtocolError::UnknownMessageSchema))
        ));
        assert_eq!(backend.pending_request_count().await, 0);
        wait_for_reconnect(&mut states).await;
        assert_eq!(backend.pending_request_count().await, 0);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn version_mismatch_stops_the_reconnect_and_keeps_the_state() {
        let directory = tempfile::tempdir().unwrap();
        let launches = directory.path().join("launches");
        let helper = helper_script(&format!(
            "echo launch >> {launches:?}\nwhile IFS= read -r _line; do\n  printf '%s\\n' '{{\"protocol\":1,\"id\":1,\"result\":[]}}'\ndone",
            launches = launches.display().to_string(),
        ));
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let mut states = backend.subscribe_backend_state();
        let mismatch = ProtocolError::VersionMismatch {
            expected: IPC_PROTOCOL_VERSION,
            received: Some(1),
        };

        let result = backend.calendars().await;
        assert!(
            matches!(&result, Err(BackendError::Protocol(error)) if *error == mismatch),
            "{result:?}"
        );
        // Without the stop, the supervisor restarts the helper after one second.
        tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
        let mut observed = Vec::new();
        while let Ok(state) = states.try_recv() {
            observed.push(state);
        }
        assert_eq!(observed.last(), Some(&BackendState::ProtocolMismatch));
        assert!(!observed.contains(&BackendState::Connected), "{observed:?}");
        let again = backend.calendars().await;
        assert!(
            matches!(&again, Err(BackendError::Protocol(error)) if *error == mismatch),
            "{again:?}"
        );
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        assert_eq!(fs::read_to_string(&launches).unwrap().lines().count(), 1);
        assert_eq!(backend.pending_request_count().await, 0);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn helper_that_exits_at_launch_restarts_with_a_growing_delay() {
        let directory = tempfile::tempdir().unwrap();
        let launches = directory.path().join("launches");
        let helper = helper_script(&format!(
            "echo launch >> {launches:?}\nexit 0",
            launches = launches.display().to_string(),
        ));
        let _backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        // The first exec of a new script can wait for the system, so the window starts at the
        // first launch.
        while !launches.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
        // A fixed delay of one second gives about six launches in this window. The backoff of
        // 1 s, 2 s and 5 s gives three: at 0 s, 1 s and 3 s, and the next one at 8 s.
        tokio::time::sleep(std::time::Duration::from_millis(5500)).await;
        let count = fs::read_to_string(&launches).unwrap().lines().count();
        assert!((2..=3).contains(&count), "{count} launches");
    }

    #[test]
    fn permission_request_waits_longer_than_the_helper_permission_dialog() {
        assert!(response_timeout("requestAccess") > HELPER_PERMISSION_WAIT);
        assert_eq!(
            response_timeout("listCalendars"),
            std::time::Duration::from_secs(30)
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn structured_calendar_error_decodes_by_code() {
        let helper = helper_script(
            "IFS= read -r _line\nprintf '{\"protocol\":2,\"id\":1,\"error\":{\"code\":\"permission_denied\",\"message\":\"opaque\"}}\\n'",
        );
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        assert!(matches!(
            backend.calendar_sources().await,
            Err(BackendError::Calendar(CalendarError::PermissionDenied))
        ));
    }

    #[test]
    fn typed_timed_create_payload_contains_only_instant_time_fields() {
        let mut draft = EventDraft::new(
            "work".into(),
            chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        );
        draft.time = crate::model::EventTimeInput::timed(
            "2026-09-10T09:00:00Z".parse().unwrap(),
            "2026-09-10T10:00:00Z".parse().unwrap(),
        )
        .unwrap();
        let payload = create_event_payload(&draft).unwrap();
        assert_eq!(payload["time"]["kind"], "timed");
        assert!(payload["time"].get("start").is_some());
        assert!(payload["time"].get("end").is_some());
        assert!(payload.get("start").is_none());
        assert!(payload.get("allDay").is_none());
    }

    #[test]
    fn typed_all_day_create_payload_carries_only_floating_dates() {
        let mut draft = EventDraft::new(
            "work".into(),
            chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        );
        draft.time = crate::model::EventTimeInput::all_day(
            chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            chrono::NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
        )
        .unwrap();
        let payload = create_event_payload(&draft).unwrap();
        assert_eq!(
            payload["time"],
            json!({
                "kind": "allDay",
                "startDate": "2026-09-10",
                "endDateExclusive": "2026-09-13",
            })
        );
        assert!(!payload.to_string().contains("T00:00:00"));
        assert!(payload.get("start").is_none());
    }

    #[test]
    fn invalid_or_legacy_create_time_does_not_produce_an_ipc_payload() {
        let mut draft = EventDraft::new(
            "work".into(),
            chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        );
        let date = chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        draft.time = crate::model::EventTimeInput::AllDay {
            start_date: date,
            end_date_exclusive: date,
        };
        assert!(matches!(
            create_event_payload(&draft),
            Err(BackendError::Invalid(_))
        ));
        draft.time = crate::model::EventTimeInput::legacy_all_day_unknown(
            "2026-09-10T00:00:00Z".parse().unwrap(),
            "2026-09-11T00:00:00Z".parse().unwrap(),
        )
        .unwrap();
        assert!(matches!(
            create_event_payload(&draft),
            Err(BackendError::Invalid(_))
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn calendar_create_round_trips_calendar_metadata() {
        let helper = helper_script(
            "IFS= read -r _line\nprintf '{\"protocol\":2,\"id\":1,\"result\":{\"id\":\"calendar-test-created-1\",\"sourceId\":\"source-test-1\",\"title\":\"Test Calendar\",\"color\":\"#336699\",\"isWritable\":true,\"permissions\":{\"canCreateEvents\":true,\"canModifyEvents\":true,\"canModifyMetadata\":false,\"canDelete\":false}}}\\n'",
        );
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let calendar = backend
            .create_calendar(CreateCalendarRequest {
                title: "Test Calendar".into(),
                color: "#336699".into(),
                source_id: "source-test-1".into(),
            })
            .await
            .unwrap();
        assert_eq!(calendar.id, "calendar-test-created-1");
        assert_eq!(calendar.source_id, "source-test-1");
        assert_eq!(calendar.color, "#336699");
        assert!(calendar.permissions.can_create_events);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn event_payload_round_trips_additive_all_day_date_metadata() {
        let helper = helper_script(
            "IFS= read -r _line\nprintf '{\"protocol\":2,\"id\":1,\"result\":[{\"id\":\"weekly-occurrence\",\"calendarId\":\"calendar-1\",\"title\":\"Weekly all-day\",\"start\":\"2026-09-09T22:00:00Z\",\"end\":\"2026-09-10T22:00:00Z\",\"allDay\":true,\"allDayStartDate\":\"2026-09-10\",\"allDayEndDateExclusive\":\"2026-09-11\",\"hasRecurrence\":true},{\"id\":\"monthly-occurrence\",\"calendarId\":\"calendar-1\",\"title\":\"Monthly all-day\",\"start\":\"2026-09-11T22:00:00Z\",\"end\":\"2026-09-12T22:00:00Z\",\"allDay\":true,\"allDayStartDate\":\"2026-09-12\",\"allDayEndDateExclusive\":\"2026-09-13\",\"hasRecurrence\":true},{\"id\":\"dst-occurrence\",\"calendarId\":\"calendar-1\",\"title\":\"DST all-day\",\"start\":\"2026-03-27T23:00:00Z\",\"end\":\"2026-03-30T22:00:00Z\",\"allDay\":true,\"allDayStartDate\":\"2026-03-28\",\"allDayEndDateExclusive\":\"2026-03-31\",\"hasRecurrence\":true},{\"id\":\"legacy-all-day\",\"calendarId\":\"calendar-1\",\"title\":\"Legacy\",\"start\":\"2026-09-09T22:00:00Z\",\"end\":\"2026-09-10T22:00:00Z\",\"allDay\":true}]}\\n'",
        );
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let events = backend
            .events(
                "2026-09-01T00:00:00Z".parse().unwrap(),
                "2026-10-01T00:00:00Z".parse().unwrap(),
                &[],
            )
            .await
            .unwrap();
        let range = |id| {
            events
                .iter()
                .find(|event| event.id == id)
                .unwrap()
                .all_day_date_range()
        };
        assert_eq!(
            range("weekly-occurrence"),
            Some((
                chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
                chrono::NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
            ))
        );
        assert_eq!(
            range("monthly-occurrence"),
            Some((
                chrono::NaiveDate::from_ymd_opt(2026, 9, 12).unwrap(),
                chrono::NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
            ))
        );
        assert_eq!(
            range("dst-occurrence"),
            Some((
                chrono::NaiveDate::from_ymd_opt(2026, 3, 28).unwrap(),
                chrono::NaiveDate::from_ymd_opt(2026, 3, 31).unwrap(),
            ))
        );
        assert_eq!(range("legacy-all-day"), None);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn fetch_events_transports_optional_calendar_date_intent() {
        let helper = helper_script(
            "IFS= read -r line\ncase \"$line\" in\n  *fetchRequest*allDayRange*2026-09-10*) printf '{\\\"protocol\\\":2,\\\"id\\\":1,\\\"result\\\":[]}\\n' ;;\n  *) printf '{\\\"protocol\\\":2,\\\"id\\\":1,\\\"error\\\":{\\\"code\\\":\\\"invalid\\\",\\\"message\\\":\\\"missing fetch intent\\\"}}\\n' ;;\nesac",
        );
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let events = backend
            .fetch_events(
                crate::model::FetchRequest {
                    instant_range: crate::model::InstantRange {
                        start: "2026-09-10T00:00:00Z".parse().unwrap(),
                        end: "2026-09-11T00:00:00Z".parse().unwrap(),
                    },
                    all_day_range: Some(crate::model::CalendarDateRange {
                        start_date: chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
                        end_date_exclusive: chrono::NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
                    }),
                },
                &[],
            )
            .await
            .unwrap();
        assert!(events.is_empty());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn calendar_create_failure_codes_round_trip() {
        for (code, expected) in [
            ("invalid_title", CalendarError::InvalidTitle),
            ("invalid_color", CalendarError::InvalidColor),
            ("source_not_found", CalendarError::SourceNotFound),
            ("permission_denied", CalendarError::PermissionDenied),
        ] {
            let helper = helper_script(&format!(
                "IFS= read -r _line\nprintf '{{\"protocol\":2,\"id\":1,\"error\":{{\"code\":\"{code}\",\"message\":\"opaque\"}}}}\\n'"
            ));
            let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
            assert!(
                matches!(backend.create_calendar(CreateCalendarRequest { title: "x".into(), color: "#336699".into(), source_id: "source-test-1".into() }).await, Err(BackendError::Calendar(error)) if error == expected)
            );
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn calendar_rename_round_trips_updated_metadata() {
        let helper = helper_script(
            "IFS= read -r _line\nprintf '{\"protocol\":2,\"id\":1,\"result\":{\"id\":\"work\",\"sourceId\":\"source-test-1\",\"title\":\"Work Renamed\",\"color\":\"#336699\",\"isWritable\":true,\"permissions\":{\"canCreateEvents\":true,\"canModifyEvents\":true,\"canModifyMetadata\":true,\"canDelete\":false}}}\\n'",
        );
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let calendar = backend
            .rename_calendar(RenameCalendarRequest {
                calendar_id: "work".into(),
                title: "Work Renamed".into(),
            })
            .await
            .unwrap();
        assert_eq!(calendar.id, "work");
        assert_eq!(calendar.title, "Work Renamed");
        assert!(calendar.permissions.can_modify_metadata);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn calendar_capabilities_advertise_only_verified_mutations() {
        let helper = helper_script(
            "IFS= read -r _line\nprintf '{\"protocol\":2,\"id\":1,\"result\":{\"canListSources\":true,\"canCreate\":true,\"canUpdate\":true,\"canDelete\":true,\"canChangeColor\":true}}\\n'",
        );
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let capabilities = backend.calendar_capabilities().await.unwrap();
        assert!(capabilities.can_create);
        assert!(capabilities.can_update);
        assert!(capabilities.can_change_color);
        assert!(capabilities.can_delete);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn calendar_rename_failure_codes_round_trip() {
        for (code, expected) in [
            ("invalid_title", CalendarError::InvalidTitle),
            ("not_found", CalendarError::NotFound),
            (
                "cannot_modify_metadata",
                CalendarError::CannotModifyMetadata,
            ),
            ("permission_denied", CalendarError::PermissionDenied),
        ] {
            let helper = helper_script(&format!(
                "IFS= read -r _line\nprintf '{{\"protocol\":2,\"id\":1,\"error\":{{\"code\":\"{code}\",\"message\":\"opaque\"}}}}\\n'"
            ));
            let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
            assert!(
                matches!(backend.rename_calendar(RenameCalendarRequest { calendar_id: "work".into(), title: "Work Renamed".into() }).await, Err(BackendError::Calendar(error)) if error == expected)
            );
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn calendar_set_color_round_trips_updated_metadata() {
        let helper = helper_script(
            "IFS= read -r _line\nprintf '{\"protocol\":2,\"id\":1,\"result\":{\"id\":\"work\",\"sourceId\":\"source-test-1\",\"title\":\"Work\",\"color\":\"#336699\",\"isWritable\":true,\"permissions\":{\"canCreateEvents\":true,\"canModifyEvents\":true,\"canModifyMetadata\":true,\"canDelete\":false}}}\\n'",
        );
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let calendar = backend
            .set_calendar_color(SetCalendarColorRequest {
                calendar_id: "work".into(),
                color: "#336699".into(),
            })
            .await
            .unwrap();
        assert_eq!(calendar.id, "work");
        assert_eq!(calendar.color, "#336699");
        assert!(calendar.permissions.can_modify_metadata);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn calendar_set_color_failure_codes_round_trip() {
        for (code, expected) in [
            ("invalid_color", CalendarError::InvalidColor),
            ("not_found", CalendarError::NotFound),
            (
                "cannot_modify_metadata",
                CalendarError::CannotModifyMetadata,
            ),
            ("permission_denied", CalendarError::PermissionDenied),
        ] {
            let helper = helper_script(&format!(
                "IFS= read -r _line\nprintf '{{\"protocol\":2,\"id\":1,\"error\":{{\"code\":\"{code}\",\"message\":\"opaque\"}}}}\\n'"
            ));
            let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
            assert!(
                matches!(backend.set_calendar_color(SetCalendarColorRequest { calendar_id: "work".into(), color: "#336699".into() }).await, Err(BackendError::Calendar(error)) if error == expected)
            );
        }
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn calendar_delete_round_trips_acknowledged_id() {
        let helper = helper_script(
            "IFS= read -r _line\nprintf '{\"protocol\":2,\"id\":1,\"result\":{\"calendarId\":\"calendar-delete-test\"}}\\n'",
        );
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let response = backend
            .delete_calendar(DeleteCalendarRequest {
                calendar_id: "calendar-delete-test".into(),
            })
            .await
            .unwrap();
        assert_eq!(response.calendar_id, "calendar-delete-test");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn calendar_delete_failure_codes_round_trip() {
        for (code, expected) in [
            ("not_found", CalendarError::NotFound),
            ("cannot_delete", CalendarError::CannotDelete),
            ("permission_denied", CalendarError::PermissionDenied),
            ("unsupported", CalendarError::Unsupported),
        ] {
            let helper = helper_script(&format!(
                "IFS= read -r _line\nprintf '{{\"protocol\":2,\"id\":1,\"error\":{{\"code\":\"{code}\",\"message\":\"opaque\"}}}}\\n'"
            ));
            let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
            assert!(
                matches!(backend.delete_calendar(DeleteCalendarRequest { calendar_id: "calendar-delete-test".into() }).await, Err(BackendError::Calendar(error)) if error == expected)
            );
        }
    }

    /// Decodes one helper line that must be a response, and returns its result.
    fn decoded_result(line: &str) -> Result<Value, BackendError> {
        match decode_message(line) {
            Ok(IncomingMessage::Response { id, result }) => {
                assert_eq!(id, 7, "{line}");
                result
            }
            Ok(IncomingMessage::StoreChanged) => panic!("{line}: expected a response"),
            Err(error) => panic!("{line}: {error}"),
        }
    }

    /// Decodes one helper line that must be rejected, and returns the protocol fault.
    fn decoded_fault(line: &str) -> ProtocolError {
        match decode_message(line) {
            Err(error) => error,
            Ok(_) => panic!("{line}: expected a protocol fault"),
        }
    }

    /// A helper error line with the given `code` and JSON `message` field.
    fn error_line(code: &str, message: &str) -> String {
        format!(
            "{{\"protocol\":2,\"id\":7,\"error\":{{\"code\":\"{code}\",\"message\":{message}}}}}"
        )
    }

    #[test]
    fn store_changed_notification_decodes_only_without_response_fields() {
        assert!(matches!(
            decode_message("{\"protocol\":2,\"notification\":\"storeChanged\"}"),
            Ok(IncomingMessage::StoreChanged)
        ));
        for line in [
            "{\"protocol\":2,\"notification\":\"storeChanged\",\"id\":1}",
            "{\"protocol\":2,\"notification\":\"storeChanged\",\"result\":null}",
            "{\"protocol\":2,\"notification\":\"storeChanged\",\"error\":{}}",
            "{\"protocol\":2,\"notification\":\"calendarChanged\"}",
            "{\"protocol\":2,\"notification\":true}",
        ] {
            assert_eq!(
                decoded_fault(line),
                ProtocolError::UnknownMessageSchema,
                "{line}"
            );
        }
    }

    #[test]
    fn message_envelope_needs_an_object_a_protocol_an_id_and_one_outcome() {
        for (line, expected) in [
            ("", ProtocolError::MalformedJson),
            ("{\"protocol\":2,", ProtocolError::MalformedJson),
            ("[1,2]", ProtocolError::UnknownMessageSchema),
            (
                "{\"id\":7,\"result\":[]}",
                ProtocolError::UnknownMessageSchema,
            ),
            (
                "{\"protocol\":\"2\",\"id\":7,\"result\":[]}",
                ProtocolError::UnknownMessageSchema,
            ),
            (
                "{\"protocol\":2,\"result\":[]}",
                ProtocolError::UnknownMessageSchema,
            ),
            (
                "{\"protocol\":2,\"id\":-7,\"result\":[]}",
                ProtocolError::UnknownMessageSchema,
            ),
            (
                "{\"protocol\":2,\"id\":7}",
                ProtocolError::UnknownMessageSchema,
            ),
            (
                "{\"protocol\":2,\"id\":7,\"result\":[],\"error\":{\"code\":\"x\"}}",
                ProtocolError::UnknownMessageSchema,
            ),
            (
                "{\"protocol\":2,\"id\":7,\"error\":\"denied\"}",
                ProtocolError::UnknownMessageSchema,
            ),
            (
                "{\"protocol\":2,\"id\":7,\"error\":{\"message\":\"no code\"}}",
                ProtocolError::UnknownMessageSchema,
            ),
            (
                &error_line("invalid", "42"),
                ProtocolError::UnknownMessageSchema,
            ),
            (
                "{\"protocol\":3,\"id\":7,\"result\":[]}",
                ProtocolError::VersionMismatch {
                    expected: IPC_PROTOCOL_VERSION,
                    received: Some(3),
                },
            ),
        ] {
            assert_eq!(decoded_fault(line), expected, "{line}");
        }
    }

    #[test]
    fn null_result_is_a_successful_response() {
        assert_eq!(
            decoded_result("{\"protocol\":2,\"id\":7,\"result\":null}").unwrap(),
            Value::Null
        );
    }

    #[test]
    fn service_error_codes_map_to_typed_backend_errors_and_keep_the_message() {
        assert!(matches!(
            decoded_result(&error_line("permissionDenied", "\"off\"")),
            Err(BackendError::PermissionDenied)
        ));
        assert!(matches!(
            decoded_result(&error_line("notFound", "\"Termin für Jürgen 🎉\"")),
            Err(BackendError::NotFound(text)) if text == "Termin für Jürgen 🎉"
        ));
        for code in ["invalid", "invalidAlarm"] {
            assert!(
                matches!(
                    decoded_result(&error_line(code, "\"bad alarm\"")),
                    Err(BackendError::Invalid(text)) if text == "bad alarm"
                ),
                "{code}"
            );
        }
        assert!(matches!(
            decoded_result(&error_line("service", "\"boom\"")),
            Err(BackendError::Service(text)) if text == "boom"
        ));
        assert!(matches!(
            decoded_result(&error_line("protocolMismatch", "\"v1\"")),
            Err(BackendError::Service(text)) if text == "v1"
        ));
    }

    #[test]
    fn service_error_without_a_message_reads_unknown_error() {
        assert!(matches!(
            decoded_result("{\"protocol\":2,\"id\":7,\"error\":{\"code\":\"service\"}}"),
            Err(BackendError::Service(text)) if text == "unknown error"
        ));
    }

    #[test]
    fn calendar_domain_error_codes_win_over_the_service_codes() {
        assert!(matches!(
            decoded_result(&error_line("read_only", "\"opaque\"")),
            Err(BackendError::Calendar(CalendarError::ReadOnly))
        ));
        assert!(matches!(
            decoded_result(&error_line("internal", "\"opaque\"")),
            Err(BackendError::Calendar(CalendarError::Internal))
        ));
    }

    #[test]
    fn unsupported_service_error_keeps_the_helper_message() {
        assert!(matches!(
            decoded_result(&error_line("unsupported", "\"RSVP in Calendar.app\"")),
            Err(BackendError::Unsupported(text)) if text == "RSVP in Calendar.app"
        ));
    }

    #[test]
    fn connection_errors_repeat_for_every_waiting_caller() {
        assert!(matches!(
            repeatable_connection_error(&BackendError::HelperExited),
            BackendError::HelperExited
        ));
        assert!(matches!(
            repeatable_connection_error(&BackendError::Protocol(ProtocolError::MalformedJson)),
            BackendError::Protocol(ProtocolError::MalformedJson)
        ));
        assert!(matches!(
            repeatable_connection_error(&BackendError::Unavailable("pipe".into())),
            BackendError::Unavailable(text) if text == "pipe"
        ));
    }

    #[test]
    fn create_payload_rejects_a_zero_length_timed_event() {
        let mut draft = EventDraft::new(
            "work".into(),
            chrono::NaiveDate::from_ymd_opt(2026, 3, 29).unwrap(),
        );
        let instant = "2026-03-29T01:00:00Z".parse().unwrap();
        draft.time = crate::model::EventTimeInput::Timed {
            start: instant,
            end: instant,
        };
        assert!(matches!(
            create_event_payload(&draft),
            Err(BackendError::Invalid(text)) if text == "invalid event time range"
        ));
    }

    #[test]
    fn legacy_update_payload_flattens_the_time_into_start_end_and_all_day() {
        let mut draft = EventDraft::new(
            "work".into(),
            chrono::NaiveDate::from_ymd_opt(2026, 10, 25).unwrap(),
        );
        "Zeitumstellung ⏰".clone_into(&mut draft.title);
        let start: DateTime<Utc> = "2026-10-25T00:30:00Z".parse().unwrap();
        let end: DateTime<Utc> = "2026-10-25T02:30:00Z".parse().unwrap();
        draft.time = crate::model::EventTimeInput::Timed { start, end };
        let payload = legacy_update_event_payload(&draft).unwrap();
        assert!(payload.get("time").is_none(), "{payload}");
        assert_eq!(payload["start"], json!(start));
        assert_eq!(payload["end"], json!(end));
        assert_eq!(payload["allDay"], json!(false));
        assert_eq!(payload["title"], json!("Zeitumstellung ⏰"));

        draft.time = crate::model::EventTimeInput::legacy_all_day_unknown(start, end).unwrap();
        assert_eq!(
            legacy_update_event_payload(&draft).unwrap()["allDay"],
            json!(true)
        );
    }

    #[test]
    fn legacy_update_payload_rejects_a_typed_all_day_time() {
        let mut draft = EventDraft::new(
            "work".into(),
            chrono::NaiveDate::from_ymd_opt(2026, 3, 29).unwrap(),
        );
        draft.time = crate::model::EventTimeInput::AllDay {
            start_date: chrono::NaiveDate::from_ymd_opt(2026, 3, 29).unwrap(),
            end_date_exclusive: chrono::NaiveDate::from_ymd_opt(2026, 3, 30).unwrap(),
        };
        assert!(matches!(
            legacy_update_event_payload(&draft),
            Err(BackendError::Invalid(text)) if text.contains("timeMutation")
        ));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn store_change_notification_reaches_change_subscribers() {
        let helper = helper_script(
            "IFS= read -r _line\nprintf '%s\\n' '{\"protocol\":2,\"notification\":\"storeChanged\"}' '{\"protocol\":2,\"id\":1,\"result\":[]}'\nsleep 5",
        );
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let mut changes = backend.subscribe_changes();
        assert!(backend.calendars().await.unwrap().is_empty());
        assert_eq!(changes.try_recv(), Ok(()));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn service_permission_denial_announces_the_permission_state() {
        let helper = helper_script(&format!(
            "IFS= read -r _line\nprintf '%s\\n' '{}'\nsleep 5",
            error_line("permissionDenied", "\"off\"").replace("\"id\":7", "\"id\":1")
        ));
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let mut states = backend.subscribe_backend_state();
        assert!(matches!(
            backend.authorization_status().await,
            Err(BackendError::PermissionDenied)
        ));
        assert_eq!(states.try_recv(), Ok(BackendState::PermissionDenied));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn calendar_permission_denial_announces_the_permission_state() {
        let helper = helper_script(
            "IFS= read -r _line\nprintf '{\"protocol\":2,\"id\":1,\"error\":{\"code\":\"permission_denied\",\"message\":\"opaque\"}}\\n'\nsleep 5",
        );
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let mut states = backend.subscribe_backend_state();
        assert!(matches!(
            backend.calendar_sources().await,
            Err(BackendError::Calendar(CalendarError::PermissionDenied))
        ));
        assert_eq!(states.try_recv(), Ok(BackendState::PermissionDenied));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn result_of_the_wrong_shape_is_invalid_data_named_after_the_method() {
        let helper = helper_script(
            "IFS= read -r _line\nprintf '%s\\n' '{\"protocol\":2,\"id\":1,\"result\":{\"not\":\"a list\"}}'\nsleep 5",
        );
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        assert!(matches!(
            backend.calendars().await,
            Err(BackendError::Invalid(text)) if text.starts_with("listCalendars response: ")
        ));
        assert_eq!(backend.pending_request_count().await, 0);
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn typed_all_day_update_fails_before_any_request_is_sent() {
        let directory = tempfile::tempdir().unwrap();
        let log = directory.path().join("requests");
        let helper = helper_script(&format!("cat > {}", log.display()));
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let mut draft = EventDraft::new(
            "work".into(),
            chrono::NaiveDate::from_ymd_opt(2026, 3, 29).unwrap(),
        );
        draft.time = crate::model::EventTimeInput::AllDay {
            start_date: chrono::NaiveDate::from_ymd_opt(2026, 3, 29).unwrap(),
            end_date_exclusive: chrono::NaiveDate::from_ymd_opt(2026, 3, 30).unwrap(),
        };
        let result = backend
            .update_event(
                draft,
                EventSpan::ThisEvent,
                AlarmMutation::Preserve,
                EventTimeMutation::ReplaceLegacy,
            )
            .await;
        assert!(matches!(result, Err(BackendError::Invalid(_))));
        assert_eq!(backend.pending_request_count().await, 0);
        assert_eq!(fs::read_to_string(&log).unwrap_or_default(), "");
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn event_writes_send_the_method_and_the_provider_target() {
        let directory = tempfile::tempdir().unwrap();
        let log = directory.path().join("requests");
        let helper = helper_script(&format!(
            "for id in 1 2 3; do\n  IFS= read -r line\n  printf '%s\\n' \"$line\" >> {}\n  printf '{{\"protocol\":2,\"id\":%s,\"result\":null}}\\n' \"$id\"\ndone\nsleep 5",
            log.display()
        ));
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        backend
            .respond_to_invitation("event-ü", InvitationResponse::Maybe)
            .await
            .unwrap();
        backend
            .delete_event(
                crate::model::EventMutationTarget {
                    provider_id: "provider-1".into(),
                    calendar_id: "calendar-1".into(),
                    occurrence_start: "2026-10-25T01:30:00Z".parse().unwrap(),
                },
                EventSpan::FutureEvents,
            )
            .await
            .unwrap();
        assert!(matches!(
            backend.request_access().await,
            Err(BackendError::Invalid(text)) if text.starts_with("requestAccess response: ")
        ));
        let requests = fs::read_to_string(&log)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(requests[0]["method"], "respondInvitation");
        assert_eq!(
            requests[0]["params"],
            json!({"id": "event-ü", "response": "maybe"})
        );
        assert_eq!(requests[1]["method"], "deleteEvent");
        assert_eq!(
            requests[1]["params"],
            json!({
                "id": "provider-1",
                "calendarId": "calendar-1",
                "occurrenceStart": "2026-10-25T01:30:00Z",
                "span": "futureEvents",
            })
        );
        assert!(requests.iter().all(|request| request["protocol"] == 2));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn call_after_the_helper_exits_reports_a_reconnect_instead_of_waiting() {
        let helper = helper_script("exit 0");
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        let mut states = backend.subscribe_backend_state();
        // The supervisor waits one second after `Restarting`, so this window has no helper.
        while tokio::time::timeout(std::time::Duration::from_secs(5), states.recv())
            .await
            .unwrap()
            .unwrap()
            != BackendState::Restarting
        {}
        let result = backend.calendar_capabilities().await;
        assert!(
            matches!(&result, Err(BackendError::Unavailable(text)) if text == "calendar service is reconnecting"),
            "{result:?}"
        );
        assert_eq!(backend.pending_request_count().await, 0);
    }
}
