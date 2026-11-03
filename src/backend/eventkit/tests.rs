use super::connection::repeatable_connection_error;
use super::protocol::{IncomingMessage, decode_message};
use super::service_path::{installed_service_path, sibling_development_service_path};
use super::*;
use crate::backend::ProtocolError;
use std::path::PathBuf;
#[cfg(unix)]
use std::{fs, os::unix::fs::PermissionsExt};

/// Limit for each wait that covers the first start of a new helper script. macOS checks a new
/// executable file at its first start, and this can take about 6 s. The limit only stops a hang.
#[cfg(unix)]
const FIRST_EXEC_LIMIT: std::time::Duration = std::time::Duration::from_secs(30);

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
        if tokio::time::timeout(FIRST_EXEC_LIMIT, states.recv())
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
    let executable = root.path().join("bin/agendr");
    let helper = root.path().join("libexec/agendr/agendr-service");
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    fs::create_dir_all(helper.parent().unwrap()).unwrap();
    fs::write(&executable, "binary").unwrap();
    fs::write(&helper, "helper").unwrap();

    assert_eq!(installed_service_path(&executable), Some(helper));
}

#[test]
fn make_build_layout_resolves_to_the_release_binary_sibling_helper() {
    let root = tempfile::tempdir().unwrap();
    let executable = root.path().join("target/release/agendr");
    let helper = root.path().join("target/release/agendr-service");
    fs::create_dir_all(executable.parent().unwrap()).unwrap();
    fs::write(&executable, "binary").unwrap();
    fs::write(&helper, "helper").unwrap();

    assert_eq!(sibling_development_service_path(&executable), Some(helper));
}

#[test]
fn helper_search_paths_preserve_an_explicit_missing_path_for_diagnostics() {
    let configured = PathBuf::from("/missing/agendr-service");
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
    format!("{{\"protocol\":2,\"id\":7,\"error\":{{\"code\":\"{code}\",\"message\":{message}}}}}")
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

/// Tells if a process with this ID still runs. A zombie counts as ended, because only the
/// reap of the runtime is missing.
#[cfg(unix)]
fn process_runs(pid: u32) -> bool {
    let output = std::process::Command::new("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .unwrap();
    let status = String::from_utf8_lossy(&output.stdout);
    let status = status.trim();
    !status.is_empty() && !status.starts_with('Z')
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
async fn create_event_sends_the_typed_payload_and_decodes_the_created_event() {
    let directory = tempfile::tempdir().unwrap();
    let log = directory.path().join("requests");
    let helper = helper_script(&format!(
        "IFS= read -r line\nprintf '%s\\n' \"$line\" > {}\nprintf '%s\\n' '{{\"protocol\":2,\"id\":1,\"result\":{{\"id\":\"created-1\",\"providerId\":\"provider-created-1\",\"calendarId\":\"work\",\"title\":\"Standup\",\"start\":\"2026-09-10T09:00:00Z\",\"end\":\"2026-09-10T10:00:00Z\"}}}}'\nsleep 5",
        log.display()
    ));
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    let mut draft = EventDraft::new(
        "work".into(),
        chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
    );
    draft.title = "Standup".into();
    // `EventDraft::new` takes the zone of the machine. A fixed zone keeps the payload stable.
    draft.time_zone = "Europe/Berlin".into();
    draft.time = crate::model::EventTimeInput::timed(
        "2026-09-10T09:00:00Z".parse().unwrap(),
        "2026-09-10T10:00:00Z".parse().unwrap(),
    )
    .unwrap();

    let created = backend.create_event(draft).await.unwrap();

    assert_eq!(created.id, "created-1");
    assert_eq!(created.provider_id.as_deref(), Some("provider-created-1"));
    assert_eq!(created.calendar_id, "work");
    assert_eq!(created.title, "Standup");
    assert_eq!(
        (created.start, created.end),
        (
            "2026-09-10T09:00:00Z".parse().unwrap(),
            "2026-09-10T10:00:00Z".parse().unwrap()
        )
    );
    let request: Value = serde_json::from_str(&fs::read_to_string(&log).unwrap()).unwrap();
    assert_eq!(request["method"], "createEvent");
    assert_eq!(request["id"], 1);
    assert_eq!(
        request["params"],
        json!({
            "event": {
                "alarms": [],
                "attendees": [],
                "availability": "busy",
                "calendarId": "work",
                "id": null,
                "location": "",
                "notes": "",
                "recurrence": [],
                "time": {
                    "kind": "timed",
                    "start": "2026-09-10T09:00:00Z",
                    "end": "2026-09-10T10:00:00Z",
                },
                "timeZone": "Europe/Berlin",
                "title": "Standup",
                "url": "",
            }
        })
    );
}

#[cfg(unix)]
#[tokio::test]
async fn create_event_with_an_empty_all_day_range_fails_before_any_request_is_sent() {
    let directory = tempfile::tempdir().unwrap();
    let log = directory.path().join("requests");
    let helper = helper_script(&format!("cat > {}", log.display()));
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    let date = chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    let mut draft = EventDraft::new("work".into(), date);
    draft.time = crate::model::EventTimeInput::AllDay {
        start_date: date,
        end_date_exclusive: date,
    };

    let result = backend.create_event(draft).await;

    assert!(
        matches!(&result, Err(BackendError::Invalid(text)) if text == "invalid event time range"),
        "{result:?}"
    );
    assert_eq!(backend.pending_request_count().await, 0);
    assert_eq!(fs::read_to_string(&log).unwrap_or_default(), "");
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
