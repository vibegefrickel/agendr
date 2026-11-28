use super::*;

#[cfg(unix)]
#[tokio::test]
async fn calendar_create_round_trips_calendar_metadata() {
    let helper = helper_script(
        "IFS= read -r _line\nprintf '{\"protocol\":4,\"id\":1,\"result\":{\"id\":\"calendar-test-created-1\",\"sourceId\":\"source-test-1\",\"title\":\"Test Calendar\",\"color\":\"#336699\",\"isWritable\":true,\"permissions\":{\"canCreateEvents\":true,\"canModifyEvents\":true,\"canModifyMetadata\":false,\"canDelete\":false}}}\\n'",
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
async fn calendar_create_failure_codes_round_trip() {
    for (code, expected) in [
        ("invalid_title", CalendarError::InvalidTitle),
        ("invalid_color", CalendarError::InvalidColor),
        ("source_not_found", CalendarError::SourceNotFound),
        ("permission_denied", CalendarError::PermissionDenied),
    ] {
        let helper = helper_script(&format!(
            "IFS= read -r _line\nprintf '{{\"protocol\":4,\"id\":1,\"error\":{{\"code\":\"{code}\",\"message\":\"opaque\"}}}}\\n'"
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
        "IFS= read -r _line\nprintf '{\"protocol\":4,\"id\":1,\"result\":{\"id\":\"work\",\"sourceId\":\"source-test-1\",\"title\":\"Work Renamed\",\"color\":\"#336699\",\"isWritable\":true,\"permissions\":{\"canCreateEvents\":true,\"canModifyEvents\":true,\"canModifyMetadata\":true,\"canDelete\":false}}}\\n'",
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
        "IFS= read -r _line\nprintf '{\"protocol\":4,\"id\":1,\"result\":{\"canListSources\":true,\"canCreate\":true,\"canUpdate\":true,\"canDelete\":true,\"canChangeColor\":true}}\\n'",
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
            "IFS= read -r _line\nprintf '{{\"protocol\":4,\"id\":1,\"error\":{{\"code\":\"{code}\",\"message\":\"opaque\"}}}}\\n'"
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
        "IFS= read -r _line\nprintf '{\"protocol\":4,\"id\":1,\"result\":{\"id\":\"work\",\"sourceId\":\"source-test-1\",\"title\":\"Work\",\"color\":\"#336699\",\"isWritable\":true,\"permissions\":{\"canCreateEvents\":true,\"canModifyEvents\":true,\"canModifyMetadata\":true,\"canDelete\":false}}}\\n'",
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
            "IFS= read -r _line\nprintf '{{\"protocol\":4,\"id\":1,\"error\":{{\"code\":\"{code}\",\"message\":\"opaque\"}}}}\\n'"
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
        "IFS= read -r _line\nprintf '{\"protocol\":4,\"id\":1,\"result\":{\"calendarId\":\"calendar-delete-test\"}}\\n'",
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
            "IFS= read -r _line\nprintf '{{\"protocol\":4,\"id\":1,\"error\":{{\"code\":\"{code}\",\"message\":\"opaque\"}}}}\\n'"
        ));
        let backend = EventKitBackend::connect(Some(helper.path())).await.unwrap();
        assert!(
            matches!(backend.delete_calendar(DeleteCalendarRequest { calendar_id: "calendar-delete-test".into() }).await, Err(BackendError::Calendar(error)) if error == expected)
        );
    }
}
