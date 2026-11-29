use super::*;
use crate::test_time::EventsInRange as _;
use jiff::{Timestamp, civil::date};

#[cfg(unix)]
#[tokio::test]
async fn event_payload_round_trips_additive_all_day_date_metadata() {
    let helper = helper_script(
        "IFS= read -r _line\nprintf '{\"protocol\":4,\"id\":1,\"result\":[{\"id\":\"weekly-occurrence\",\"calendarId\":\"calendar-1\",\"title\":\"Weekly all-day\",\"start\":\"2026-09-09T22:00:00Z\",\"end\":\"2026-09-10T22:00:00Z\",\"allDay\":true,\"allDayStartDate\":\"2026-09-10\",\"allDayEndDateExclusive\":\"2026-09-11\",\"hasRecurrence\":true},{\"id\":\"monthly-occurrence\",\"calendarId\":\"calendar-1\",\"title\":\"Monthly all-day\",\"start\":\"2026-09-11T22:00:00Z\",\"end\":\"2026-09-12T22:00:00Z\",\"allDay\":true,\"allDayStartDate\":\"2026-09-12\",\"allDayEndDateExclusive\":\"2026-09-13\",\"hasRecurrence\":true},{\"id\":\"dst-occurrence\",\"calendarId\":\"calendar-1\",\"title\":\"DST all-day\",\"start\":\"2026-03-27T23:00:00Z\",\"end\":\"2026-03-30T22:00:00Z\",\"allDay\":true,\"allDayStartDate\":\"2026-03-28\",\"allDayEndDateExclusive\":\"2026-03-31\",\"hasRecurrence\":true},{\"id\":\"legacy-all-day\",\"calendarId\":\"calendar-1\",\"title\":\"Legacy\",\"start\":\"2026-09-09T22:00:00Z\",\"end\":\"2026-09-10T22:00:00Z\",\"allDay\":true}]}\\n'",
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
        Some((date(2026, 9, 10), date(2026, 9, 11),))
    );
    assert_eq!(
        range("monthly-occurrence"),
        Some((date(2026, 9, 12), date(2026, 9, 13),))
    );
    assert_eq!(
        range("dst-occurrence"),
        Some((date(2026, 3, 28), date(2026, 3, 31),))
    );
    assert_eq!(range("legacy-all-day"), None);
}

#[cfg(unix)]
#[tokio::test]
async fn fetch_events_transports_optional_calendar_date_intent() {
    let helper = helper_script(
        "IFS= read -r line\ncase \"$line\" in\n  *fetchRequest*allDayRange*2026-09-10*) printf '{\\\"protocol\\\":4,\\\"id\\\":1,\\\"result\\\":[]}\\n' ;;\n  *) printf '{\\\"protocol\\\":4,\\\"id\\\":1,\\\"error\\\":{\\\"code\\\":\\\"invalid\\\",\\\"message\\\":\\\"missing fetch intent\\\"}}\\n' ;;\nesac",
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
                    start_date: date(2026, 9, 10),
                    end_date_exclusive: date(2026, 9, 11),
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
async fn store_change_notification_reaches_change_subscribers() {
    let helper = helper_script(
        "IFS= read -r _line\nprintf '%s\\n' '{\"protocol\":4,\"notification\":\"storeChanged\"}' '{\"protocol\":4,\"id\":1,\"result\":[]}'\nsleep 5",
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
        "IFS= read -r _line\nprintf '{\"protocol\":4,\"id\":1,\"error\":{\"code\":\"permission_denied\",\"message\":\"opaque\"}}\\n'\nsleep 5",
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
async fn a_read_after_a_permission_denial_announces_the_connection_again() {
    let helper = helper_script(
        "IFS= read -r _line\nprintf '{\"protocol\":4,\"id\":1,\"error\":{\"code\":\"permissionDenied\",\"message\":\"off\"}}\\n'\nIFS= read -r _line\nprintf '{\"protocol\":4,\"id\":2,\"result\":\"denied\"}\\n'\nIFS= read -r _line\nprintf '{\"protocol\":4,\"id\":3,\"result\":[]}\\n'\nsleep 5",
    );
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    let mut states = backend.subscribe_backend_state();
    assert!(matches!(
        backend.calendars().await,
        Err(BackendError::PermissionDenied)
    ));
    assert_eq!(states.try_recv(), Ok(BackendState::PermissionDenied));
    backend.authorization_status().await.unwrap();
    assert!(
        states.try_recv().is_err(),
        "the access methods prove no access"
    );
    assert!(backend.calendars().await.unwrap().is_empty());
    assert_eq!(states.try_recv(), Ok(BackendState::Connected));
}

#[cfg(unix)]
#[tokio::test]
async fn result_of_the_wrong_shape_is_invalid_data_named_after_the_method() {
    let helper = helper_script(
        "IFS= read -r _line\nprintf '%s\\n' '{\"protocol\":4,\"id\":1,\"result\":{\"not\":\"a list\"}}'\nsleep 5",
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
    let mut draft = EventDraft::new_fixed("work".into(), date(2026, 3, 29));
    draft.time = crate::model::EventTimeInput::AllDay {
        start_date: date(2026, 3, 29),
        end_date_exclusive: date(2026, 3, 30),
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
        "for id in 1 2; do\n  IFS= read -r line\n  printf '%s\\n' \"$line\" >> {}\n  printf '{{\"protocol\":4,\"id\":%s,\"result\":null}}\\n' \"$id\"\ndone\nsleep 5",
        log.display()
    ));
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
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
    assert_eq!(requests[0]["method"], "deleteEvent");
    assert_eq!(
        requests[0]["params"],
        json!({
            "id": "provider-1",
            "calendarId": "calendar-1",
            "occurrenceStart": "2026-10-25T01:30:00Z",
            "span": "futureEvents",
        })
    );
    assert!(requests.iter().all(|request| request["protocol"] == 4));
}

#[cfg(unix)]
#[tokio::test]
async fn create_event_sends_the_typed_payload_and_decodes_the_created_event() {
    let directory = tempfile::tempdir().unwrap();
    let log = directory.path().join("requests");
    let helper = helper_script(&format!(
        "IFS= read -r line\nprintf '%s\\n' \"$line\" > {}\nprintf '%s\\n' '{{\"protocol\":4,\"id\":1,\"result\":{{\"id\":\"created-1\",\"providerId\":\"provider-created-1\",\"calendarId\":\"work\",\"title\":\"Standup\",\"start\":\"2026-09-10T09:00:00Z\",\"end\":\"2026-09-10T10:00:00Z\"}}}}'\nsleep 5",
        log.display()
    ));
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    let mut draft = EventDraft::new_fixed("work".into(), date(2026, 9, 10));
    draft.title = "Standup".into();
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
    let date = date(2026, 9, 10);
    let mut draft = EventDraft::new_fixed("work".into(), date);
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
async fn fetch_and_delete_send_their_instants_in_the_wire_form() {
    let directory = tempfile::tempdir().unwrap();
    let requests = directory.path().join("requests");
    let helper = helper_script(&format!(
        "requests={requests:?}\nIFS= read -r line\nprintf '%s\\n' \"$line\" >> \"$requests\"\nprintf '%s\\n' '{{\"protocol\":4,\"id\":1,\"result\":[]}}'\nIFS= read -r line\nprintf '%s\\n' \"$line\" >> \"$requests\"\nprintf '%s\\n' '{{\"protocol\":4,\"id\":2,\"result\":null}}'\nsleep 5"
    ));
    let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
    // A fraction of whole milliseconds shows the difference: jiff writes `.5`, the wire `.500`.
    let start: Timestamp = "2026-09-10T08:00:00.5Z".parse().unwrap();
    let end: Timestamp = "2026-09-11T08:00:00.25Z".parse().unwrap();
    let request = crate::model::FetchRequest {
        instant_range: crate::model::InstantRange { start, end },
        all_day_range: None,
    };
    assert!(backend.fetch_events(request, &[]).await.unwrap().is_empty());
    let target = crate::model::EventMutationTarget {
        provider_id: "event-1".into(),
        calendar_id: "calendar-1".into(),
        occurrence_start: start,
    };
    backend
        .delete_event(target, EventSpan::ThisEvent)
        .await
        .unwrap();
    let lines = fs::read_to_string(&requests).unwrap();
    let params = lines
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["params"].clone())
        .collect::<Vec<_>>();
    assert_eq!(params[0]["start"], instant::wire(start));
    assert_eq!(params[0]["end"], instant::wire(end));
    assert_eq!(params[1]["occurrenceStart"], instant::wire(start));
}
