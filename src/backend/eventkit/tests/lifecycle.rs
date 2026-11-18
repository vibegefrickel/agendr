use super::*;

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
            tokio::time::timeout(FIRST_EXEC_LIMIT, states.recv())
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
    let helper = helper_with_one_fault(&directory, "{\"protocol\":3,\"id\":1}");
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
    tokio::time::timeout(FIRST_EXEC_LIMIT, async {
        while !launches.exists() {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the helper script never started");
    // A fixed delay of one second gives about six launches in this window. The backoff of
    // 1 s, 2 s and 5 s gives three: at 0 s, 1 s and 3 s, and the next one at 8 s.
    tokio::time::sleep(std::time::Duration::from_millis(5500)).await;
    let count = fs::read_to_string(&launches).unwrap().lines().count();
    assert!((2..=3).contains(&count), "{count} launches");
}

#[cfg(unix)]
#[tokio::test]
async fn dropping_the_backend_stops_the_helper_and_its_tasks() {
    let helper = helper_script("while IFS= read -r _line; do :; done");
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    let pid = backend
        .resources
        .child
        .lock()
        .await
        .as_ref()
        .and_then(tokio::process::Child::id)
        .unwrap();
    let resources = Arc::downgrade(&backend.resources);
    assert!(process_runs(pid));
    drop(backend);
    let ended = tokio::time::timeout(FIRST_EXEC_LIMIT, async {
        while resources.strong_count() > 0 || process_runs(pid) {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await;
    assert!(
        ended.is_ok(),
        "after the drop: {} strong references, helper runs: {}",
        resources.strong_count(),
        process_runs(pid)
    );
}

/// A log writer that collects the formatted lines for a test to read.
#[cfg(unix)]
#[derive(Clone, Default)]
struct LogCapture(Arc<std::sync::Mutex<Vec<u8>>>);

#[cfg(unix)]
impl std::io::Write for LogCapture {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let mut lines = self
            .0
            .lock()
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        lines.extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[cfg(unix)]
#[tokio::test]
async fn helper_start_logs_the_binary_path_the_build_time_and_the_ids() {
    let capture = LogCapture::default();
    let writer = capture.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let guard = tracing::subscriber::set_default(subscriber);
    let helper = helper_script("while IFS= read -r _line; do :; done");

    let _backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    drop(guard);

    let log = String::from_utf8(capture.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("helper started"), "{log}");
    assert!(log.contains("agendr::backend::eventkit"), "{log}");
    assert!(
        log.contains(&format!("path={}", helper.path().display())),
        "{log}"
    );
    assert!(log.contains("mtime_unix="), "{log}");
    assert!(!log.contains("mtime_unix=unavailable"), "{log}");
    assert!(
        log.contains(&format!("parent_pid={}", std::process::id())),
        "{log}"
    );
    assert!(!log.contains("child_pid=0 "), "{log}");
    assert!(log.contains("child_pid="), "{log}");
    assert!(
        log.contains(&format!("protocol={IPC_PROTOCOL_VERSION}")),
        "{log}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn start_connection_does_not_start_a_second_helper_while_one_runs() {
    let helper = helper_script("while IFS= read -r _line; do :; done");
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    let child_id = async || {
        backend
            .resources
            .child
            .lock()
            .await
            .as_ref()
            .and_then(tokio::process::Child::id)
    };
    let first_child = child_id().await;
    assert!(first_child.is_some());

    let result = EventKitBackend::start_connection(&backend.resources).await;

    // A second start replaces the child before it returns, so the pid shows it at once.
    assert!(result.is_ok());
    assert_eq!(child_id().await, first_child);
}

#[cfg(unix)]
#[tokio::test]
async fn unreadable_helper_output_ends_the_connection_as_unavailable() {
    // A line with invalid UTF-8 makes the read of the stdout fail.
    let helper = helper_script("IFS= read -r _line\nprintf '\\377\\376\\n'\nsleep 5");
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    let (sender, receiver) = oneshot::channel();
    backend.resources.pending.lock().await.insert(1, sender);
    {
        use tokio::io::AsyncWriteExt as _;
        let mut writer = backend.resources.writer.lock().await;
        writer.as_mut().unwrap().write_all(b"go\n").await.unwrap();
    }

    let result = tokio::time::timeout(FIRST_EXEC_LIMIT, receiver)
        .await
        .unwrap()
        .unwrap();

    assert!(
        matches!(result, Err(BackendError::Unavailable(_))),
        "{result:?}"
    );
}

#[cfg(unix)]
#[tokio::test]
async fn a_restart_that_cannot_start_the_helper_reports_disconnected_and_tries_again() {
    let directory = tempfile::tempdir().unwrap();
    let helper = directory.path().join("helper");
    fs::write(&helper, "#!/bin/sh\nexit 0\n").unwrap();
    fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
    let backend = EventKitBackend::connect(Some(&helper)).await.unwrap();
    let mut states = backend.subscribe_backend_state();
    // The helper exits at once, so the reader asks for a restart. Without the file, the
    // restart cannot start a helper.
    fs::remove_file(&helper).unwrap();

    let mut observed = Vec::new();
    tokio::time::timeout(FIRST_EXEC_LIMIT, async {
        loop {
            observed.push(states.recv().await.unwrap());
            if observed
                .windows(2)
                .any(|pair| pair == [BackendState::Restarting, BackendState::Disconnected])
            {
                return;
            }
        }
    })
    .await
    .expect("the failed restart never reported Disconnected");
    assert!(!observed.contains(&BackendState::Connected), "{observed:?}");
    assert_eq!(backend.pending_request_count().await, 0);
}
