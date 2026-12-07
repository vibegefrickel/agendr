//! The request path of the `EventKit` backend: write one line, wait for the reply.

use super::{
    BackendError, BackendState, CalendarError, EventKitBackend, IPC_PROTOCOL_VERSION, ProtocolError,
};
use crate::channel::SendOrDrop as _;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::sync::atomic::Ordering;
use tokio::{
    io::{AsyncWrite, AsyncWriteExt},
    sync::oneshot,
};

/// The time that the helper waits for an answer to the permission dialog (`requestAccess` in
/// `CalendarAccess.swift`).
pub(super) const HELPER_PERMISSION_WAIT: std::time::Duration = std::time::Duration::from_secs(60);

/// Gives the time to wait for a reply. The permission dialog waits for the user, so its request
/// waits longer than the helper. Then the helper reports the timeout, not the client.
pub(super) fn response_timeout(method: &str) -> std::time::Duration {
    if method == "requestAccess" {
        HELPER_PERMISSION_WAIT + std::time::Duration::from_secs(15)
    } else {
        std::time::Duration::from_secs(30)
    }
}

/// Keeps the write steps in one place, so that the caller converts one failure text.
async fn write_line<W: AsyncWrite + Unpin>(writer: &mut W, request: &[u8]) -> Result<(), String> {
    writer
        .write_all(request)
        .await
        .map_err(|error| error.to_string())?;
    writer
        .write_all(b"\n")
        .await
        .map_err(|error| error.to_string())?;
    writer.flush().await.map_err(|error| error.to_string())
}

impl EventKitBackend {
    /// Calls a `calendar.*` method, where the helper code `unsupported` is a calendar-domain error.
    pub(super) async fn call_calendar<T: DeserializeOwned>(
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
    pub(super) async fn call<T: DeserializeOwned>(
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
        self.write_request(id, &request).await?;
        self.await_reply(id, method, receive).await
    }

    /// A recorded mismatch fails the call, because the helper sends no reply after it.
    async fn recorded_mismatch(&self) -> Option<ProtocolError> {
        *self.resources.mismatch.lock().await
    }

    /// Fails early, so that no caller waits for a reply that never comes. Every failure removes the
    /// pending entry of `id`.
    async fn write_request(&self, id: u64, request: &[u8]) -> Result<(), BackendError> {
        // The reader records a mismatch before it clears the writer. A write in between gets
        // no reply, so the call fails here. A mismatch after this check drains the call.
        if let Some(error) = self.recorded_mismatch().await {
            self.pending.lock().await.remove(&id);
            return Err(BackendError::Protocol(error));
        }
        let write_result = {
            let mut guard = self.resources.writer.lock().await;
            let Some(writer) = guard.as_mut() else {
                drop(guard);
                self.pending.lock().await.remove(&id);
                if let Some(error) = self.recorded_mismatch().await {
                    return Err(BackendError::Protocol(error));
                }
                self.resources.reconnect.send_or_drop(());
                return Err(BackendError::Unavailable(
                    "calendar service is reconnecting".into(),
                ));
            };
            write_line(writer, request).await
        };
        if let Err(error) = write_result {
            self.pending.lock().await.remove(&id);
            self.disconnect().await;
            return Err(BackendError::Unavailable(error));
        }
        Ok(())
    }

    /// Waits for the reply of `id`. A timeout removes the pending entry and counts toward a
    /// restart.
    async fn await_reply(
        &self,
        id: u64,
        method: &str,
        receive: oneshot::Receiver<Result<Value, BackendError>>,
    ) -> Result<Value, BackendError> {
        #[cfg(test)]
        let timeout = self
            .request_timeout
            .unwrap_or_else(|| response_timeout(method));
        #[cfg(not(test))]
        let timeout = response_timeout(method);
        match tokio::time::timeout(timeout, receive).await {
            Ok(Ok(result)) => {
                self.consecutive_timeouts.store(0, Ordering::Relaxed);
                self.announce_permission(method, &result);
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

    /// Sends `PermissionDenied` on a permission error. The user can grant the access while the
    /// helper runs, so the next reply that proves read access sends `Connected`.
    fn announce_permission(&self, method: &str, result: &Result<Value, BackendError>) {
        let denied = &self.resources.permission_denied;
        match result {
            Err(
                BackendError::PermissionDenied
                | BackendError::Calendar(CalendarError::PermissionDenied),
            ) => {
                denied.store(true, Ordering::Relaxed);
                self.resources
                    .states
                    .send_or_drop(BackendState::PermissionDenied);
            }
            // The access methods succeed without access. These two methods need read access.
            Ok(_)
                if matches!(method, "listCalendars" | "fetchEvents")
                    && denied.swap(false, Ordering::Relaxed) =>
            {
                self.resources.states.send_or_drop(BackendState::Connected);
            }
            _ => {}
        }
    }

    /// Counts the calls that wait for a reply, for the tests of the cleanup.
    pub async fn pending_request_count(&self) -> usize {
        self.pending.lock().await.len()
    }
}
