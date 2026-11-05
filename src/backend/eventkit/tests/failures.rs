use super::*;
use crate::backend::eventkit::request::{HELPER_PERMISSION_WAIT, response_timeout};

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
async fn call_after_the_helper_exits_reports_a_reconnect_instead_of_waiting() {
    let helper = helper_script("exit 0");
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    // Only `start_connection` sets a writer, and it holds the spawn lock. While the test holds
    // that lock, a closed connection stays closed. So the test cannot miss the window.
    let spawn_guard = backend.resources.spawn_lock.lock().await;
    tokio::time::timeout(FIRST_EXEC_LIMIT, async {
        while backend.resources.writer.lock().await.is_some() {
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("the reader closes the connection after the helper exits");
    // The call path must not take the spawn lock. If it starts the helper inline, the call
    // waits for the lock of the test. The limit then gives a clear failure, not a hang.
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        backend.calendar_capabilities(),
    )
    .await
    .expect("the call waits for the spawn lock that the test holds");
    drop(spawn_guard);
    assert!(
        matches!(&result, Err(BackendError::Unavailable(text)) if text == "calendar service is reconnecting"),
        "{result:?}"
    );
    assert_eq!(backend.pending_request_count().await, 0);
}

#[cfg(unix)]
#[tokio::test]
async fn call_after_a_version_mismatch_fails_at_once_while_the_writer_stays_open() {
    let helper = helper_script("while IFS= read -r _line; do :; done");
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    let mismatch = ProtocolError::VersionMismatch {
        expected: IPC_PROTOCOL_VERSION,
        received: Some(1),
    };
    // The reader records the mismatch before it clears the writer. This is the state between.
    *backend.resources.mismatch.lock().await = Some(mismatch);
    let result = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        backend.calendar_capabilities(),
    )
    .await
    .expect("the call waits for a helper that never answers");
    assert!(
        matches!(&result, Err(BackendError::Protocol(error)) if *error == mismatch),
        "{result:?}"
    );
    assert_eq!(backend.pending_request_count().await, 0);
}

#[cfg(unix)]
#[tokio::test]
async fn failed_request_write_drops_the_helper_and_restarts_it() {
    let directory = tempfile::tempdir().unwrap();
    let pids = directory.path().join("pids");
    // The helper closes its stdin after the first request. The next write meets a closed pipe.
    let helper = helper_script(&format!(
        "IFS= read -r _line\necho $$ >> {}\nexec 0<&-\nprintf '%s\\n' '{{\"protocol\":2,\"id\":1,\"result\":[]}}'\nexec sleep 30",
        pids.display()
    ));
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    let mut states = backend.subscribe_backend_state();
    assert_eq!(backend.calendars().await.unwrap(), vec![]);

    let result = backend.calendar_sources().await;
    // The supervisor restarts the helper one second after the drop, and that restart also
    // kills an old helper. So the check must end before that second. Without the kill in the
    // drop, the helper lives until the restart.
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(900);

    assert!(
        matches!(&result, Err(BackendError::Unavailable(text)) if text == "Broken pipe (os error 32)"),
        "{result:?}"
    );
    assert_eq!(backend.pending_request_count().await, 0);
    assert_eq!(states.try_recv(), Ok(BackendState::Disconnected));
    let first_helper = fs::read_to_string(&pids).unwrap().trim().to_owned();
    let helper_is_gone = || {
        let output = std::process::Command::new("ps")
            .args(["-o", "stat=", "-p", &first_helper])
            .output()
            .unwrap();
        let state = String::from_utf8_lossy(&output.stdout).trim().to_owned();
        state.is_empty() || state.starts_with('Z')
    };
    while !helper_is_gone() && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
    assert!(helper_is_gone(), "helper {first_helper} still runs");
    wait_for_reconnect(&mut states).await;
}

#[cfg(unix)]
#[tokio::test]
async fn disconnect_after_a_version_mismatch_keeps_the_connection_closed() {
    let helper = helper_script("while IFS= read -r _line; do :; done");
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    let mut states = backend.subscribe_backend_state();
    *backend.resources.mismatch.lock().await = Some(ProtocolError::VersionMismatch {
        expected: IPC_PROTOCOL_VERSION,
        received: Some(1),
    });

    backend.disconnect().await;

    assert!(backend.resources.writer.lock().await.is_some());
    assert!(backend.resources.child.lock().await.is_some());
    assert_eq!(
        states.try_recv(),
        Err(broadcast::error::TryRecvError::Empty)
    );
}

#[cfg(unix)]
#[tokio::test]
async fn mismatch_recorded_while_a_call_waits_for_the_writer_fails_the_call() {
    let helper = helper_script("while IFS= read -r _line; do :; done");
    let backend = Arc::new(EventKitBackend::connect(Some(helper.path())).await.unwrap());
    let mismatch = ProtocolError::VersionMismatch {
        expected: IPC_PROTOCOL_VERSION,
        received: Some(1),
    };
    // The call passes the first mismatch check and then waits for the writer lock.
    let mut writer = backend.resources.writer.lock().await;
    let call = tokio::spawn({
        let backend = Arc::clone(&backend);
        async move { backend.calendar_capabilities().await }
    });
    while backend.pending_request_count().await == 0 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    // The reader records the mismatch, and then it clears the writer.
    *backend.resources.mismatch.lock().await = Some(mismatch);
    *writer = None;
    drop(writer);

    let result = call.await.unwrap();
    assert!(
        matches!(&result, Err(BackendError::Protocol(error)) if *error == mismatch),
        "{result:?}"
    );
    assert_eq!(backend.pending_request_count().await, 0);
}

#[cfg(unix)]
#[tokio::test]
async fn call_whose_response_channel_closes_reports_a_disconnect() {
    let helper = helper_script("while IFS= read -r _line; do :; done");
    let backend = Arc::new(EventKitBackend::connect(Some(helper.path())).await.unwrap());
    let call = tokio::spawn({
        let backend = Arc::clone(&backend);
        async move { backend.calendars().await }
    });
    while backend.pending_request_count().await == 0 {
        tokio::time::sleep(std::time::Duration::from_millis(10)).await;
    }
    // A dropped sender closes the channel without an answer.
    backend.pending.lock().await.clear();

    let result = tokio::time::timeout(std::time::Duration::from_secs(5), call)
        .await
        .expect("the call must not wait for the timeout")
        .unwrap();
    assert!(
        matches!(&result, Err(BackendError::Unavailable(text)) if text == "calendar service disconnected"),
        "{result:?}"
    );
    assert_eq!(backend.pending_request_count().await, 0);
}

#[cfg(unix)]
#[tokio::test]
async fn three_timeouts_in_a_row_drop_the_helper() {
    let helper = helper_script("while IFS= read -r _line; do :; done");
    let mut backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    backend.request_timeout = Some(std::time::Duration::from_millis(200));
    let mut states = backend.subscribe_backend_state();

    for _ in 0..2 {
        let result = backend.calendars().await;
        assert!(
            matches!(&result, Err(BackendError::Timeout(method)) if method == "listCalendars"),
            "{result:?}"
        );
        assert_eq!(
            states.try_recv(),
            Err(broadcast::error::TryRecvError::Empty)
        );
    }
    let result = backend.calendars().await;

    assert!(
        matches!(result, Err(BackendError::Timeout(_))),
        "{result:?}"
    );
    assert_eq!(states.try_recv(), Ok(BackendState::Disconnected));
    assert_eq!(backend.pending_request_count().await, 0);
}
