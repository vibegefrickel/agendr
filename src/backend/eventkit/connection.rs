//! The helper process: start, the reader of its stdout, and the restart after an exit.

use super::protocol::{IncomingMessage, decode_message};
use super::{EventKitBackend, IPC_PROTOCOL_VERSION};
use crate::backend::{BackendError, BackendState, ProtocolError};
use crate::channel::SendOrDrop as _;
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
    sync::{
        Arc, Weak,
        atomic::{AtomicBool, Ordering},
    },
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::{Child, ChildStdin, ChildStdout, Command},
    sync::{Mutex, broadcast, mpsc, oneshot},
};

/// The log target of the client. It names the parent module, so that all client lines share
/// one target.
const LOG_TARGET: &str = "agendr::backend::eventkit";

/// The callers that wait for a reply, by request ID.
pub(super) type Pending = HashMap<u64, oneshot::Sender<Result<Value, BackendError>>>;

/// Hands a reply to the caller that waits for it.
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

/// Copies the error that ended the connection, so that each waiting caller gets its own value.
pub(super) fn repeatable_connection_error(error: &BackendError) -> BackendError {
    match error {
        BackendError::HelperExited => BackendError::HelperExited,
        BackendError::Protocol(error) => BackendError::Protocol(*error),
        BackendError::Unavailable(error) => BackendError::Unavailable(error.clone()),
        _ => unreachable!("reader terminal errors are connection-level only"),
    }
}

/// The state that the client, the reader task and the restart task share.
pub(super) struct ConnectionResources {
    pub(super) service: PathBuf,
    pub(super) writer: Arc<Mutex<Option<ChildStdin>>>,
    pub(super) child: Arc<Mutex<Option<Child>>>,
    pub(super) pending: Arc<Mutex<Pending>>,
    pub(super) changes: broadcast::Sender<()>,
    pub(super) states: broadcast::Sender<BackendState>,
    pub(super) reconnect: mpsc::Sender<()>,
    pub(super) spawn_lock: Mutex<()>,
    /// Tells if the current helper sent a message. A helper that dies before its first message
    /// keeps the restart delay growing.
    pub(super) answered: AtomicBool,
    /// Tells if the last sent state is `PermissionDenied`. Only then a successful reply sends
    /// `Connected` again.
    pub(super) permission_denied: AtomicBool,
    /// Holds the version mismatch of a helper. A new start of the same helper gives the same
    /// mismatch, so agendr does not start it again.
    pub(super) mismatch: Mutex<Option<ProtocolError>>,
}

impl EventKitBackend {
    /// Restarts the helper after each restart request. It holds only a weak reference, so a
    /// dropped backend ends the task.
    pub(super) fn spawn_reconnect_supervisor(
        connection: Weak<ConnectionResources>,
        mut requests: mpsc::Receiver<()>,
    ) {
        tokio::spawn(async move {
            let mut attempt = 0;
            while requests.recv().await.is_some() {
                let Some(resources) = connection.upgrade() else {
                    return;
                };
                // A request of a caller can come after the reconnect succeeded. This loop never
                // drops a request, because a helper that exits at once sends its request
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
                drop(resources);
                if Self::restart_with_backoff(&connection, &mut attempt)
                    .await
                    .is_none()
                {
                    return;
                }
            }
        });
    }

    /// Starts the helper again until it runs, with a growing delay. It holds no strong reference
    /// while it sleeps, so a dropped backend stops it. Gives `None` after the drop.
    async fn restart_with_backoff(
        connection: &Weak<ConnectionResources>,
        attempt: &mut usize,
    ) -> Option<()> {
        const BACKOFF: [u64; 5] = [1, 2, 5, 10, 30];
        loop {
            connection
                .upgrade()?
                .states
                .send_or_drop(BackendState::Restarting);
            tokio::time::sleep(std::time::Duration::from_secs(BACKOFF[*attempt])).await;
            *attempt = (*attempt + 1).min(BACKOFF.len() - 1);
            let resources = connection.upgrade()?;
            if matches!(Self::start_connection(&resources).await, Ok(())) {
                return Some(());
            }
            resources.states.send_or_drop(BackendState::Disconnected);
        }
    }

    /// Starts the helper and its reader task. If a helper runs, nothing happens.
    pub(super) async fn start_connection(
        resources: &Arc<ConnectionResources>,
    ) -> Result<(), BackendError> {
        let _guard = resources.spawn_lock.lock().await;
        if resources.writer.lock().await.is_some() {
            return Ok(());
        }
        // The terminal sends Ctrl-C and Ctrl-\ to its foreground process group. The own group
        // keeps them from the helper while the external editor runs in cooked mode. The drop and
        // the end of stdin still stop it.
        let mut child = Command::new(&resources.service)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|error| {
                BackendError::Unavailable(format!(
                    "starting {}: {error}",
                    resources.service.display()
                ))
            })?;
        log_helper_start(&resources.service, &child);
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
        // The reader holds only a weak reference. A dropped backend drops the child, the kill
        // closes stdout, and the reader ends.
        let connection = Arc::downgrade(resources);
        tokio::spawn(async move {
            let terminal_error = read_messages(stdout, &connection).await;
            if let Some(resources) = connection.upgrade() {
                close_connection(&resources, terminal_error).await;
            }
        });
        resources.permission_denied.store(false, Ordering::Relaxed);
        resources.states.send_or_drop(BackendState::Connected);
        Ok(())
    }
}

/// Logs which helper binary runs, so that a log shows a stale build.
fn log_helper_start(service: &Path, child: &Child) {
    if tracing::enabled!(target: LOG_TARGET, tracing::Level::DEBUG) {
        let metadata = std::fs::metadata(service).ok();
        let modified = metadata
            .and_then(|value| value.modified().ok())
            .and_then(|value| value.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or_else(|| "unavailable".into(), |value| value.as_secs().to_string());
        tracing::debug!(
            target: LOG_TARGET,
            path = %service.display(),
            mtime_unix = %modified,
            parent_pid = std::process::id(),
            child_pid = child.id().unwrap_or(0),
            protocol = IPC_PROTOCOL_VERSION,
            "helper started"
        );
    }
}

/// Reads the helper lines and hands each reply to its caller. Gives the error that ended the
/// connection: the helper exited, the read failed or a line broke the protocol. It holds a strong
/// reference only for one message, so that a dropped backend can drop the child.
async fn read_messages(
    stdout: ChildStdout,
    connection: &Weak<ConnectionResources>,
) -> BackendError {
    let mut lines = BufReader::new(stdout).lines();
    loop {
        match lines.next_line().await {
            Ok(Some(line)) => {
                let message = match decode_message(&line) {
                    Ok(message) => message,
                    Err(error) => return BackendError::Protocol(error),
                };
                let Some(resources) = connection.upgrade() else {
                    return BackendError::HelperExited;
                };
                resources.answered.store(true, Ordering::Relaxed);
                match message {
                    IncomingMessage::StoreChanged => {
                        resources.changes.send_or_drop(());
                    }
                    IncomingMessage::Response { id, result } => {
                        let sender = resources.pending.lock().await.remove(&id);
                        if let Some(sender) = sender {
                            reply(sender, result);
                        }
                    }
                }
            }
            Ok(None) => return BackendError::HelperExited,
            Err(error) => return BackendError::Unavailable(error.to_string()),
        }
    }
}

/// The time that the helper gets to exit after the end of its stdin. Then the drop of the child
/// kills it.
const HELPER_EXIT_LIMIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Closes the stdin of the helper and waits until the helper exits, so that it ends on EOF and
/// not by SIGKILL. After `HELPER_EXIT_LIMIT`, `kill_on_drop` ends it.
pub(super) async fn close_helper(resources: &ConnectionResources) {
    drop(resources.writer.lock().await.take());
    let Some(mut child) = resources.child.lock().await.take() else {
        return;
    };
    if tokio::time::timeout(HELPER_EXIT_LIMIT, child.wait())
        .await
        .is_err()
    {
        tracing::warn!("the helper did not exit after the end of its stdin, so agendr kills it");
    }
}

/// Fails each waiting call and clears the connection. A restart follows, except after a version
/// mismatch, because the same helper gives the same mismatch again.
async fn close_connection(resources: &ConnectionResources, terminal_error: BackendError) {
    let mismatch = match terminal_error {
        BackendError::Protocol(error @ ProtocolError::VersionMismatch { .. }) => {
            *resources.mismatch.lock().await = Some(error);
            true
        }
        _ => false,
    };
    let mut waiting = resources.pending.lock().await;
    #[expect(
        clippy::iter_over_hash_type,
        reason = "each caller has its own reply channel, so the order of the replies is not visible"
    )]
    for (_, sender) in waiting.drain() {
        reply(sender, Err(repeatable_connection_error(&terminal_error)));
    }
    drop(waiting);
    *resources.writer.lock().await = None;
    *resources.child.lock().await = None;
    if mismatch {
        resources
            .states
            .send_or_drop(BackendState::ProtocolMismatch);
        return;
    }
    resources.states.send_or_drop(BackendState::Disconnected);
    resources.reconnect.send_or_drop(());
}
