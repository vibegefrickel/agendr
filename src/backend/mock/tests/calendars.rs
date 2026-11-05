use super::*;

#[tokio::test]
async fn renames_writable_calendar_with_advertised_capability() {
    let backend = MockBackend::seeded();
    let capabilities = backend.calendar_capabilities().await.unwrap();
    assert!(capabilities.can_create);
    assert!(capabilities.can_update);
    assert!(capabilities.can_change_color);
    assert!(capabilities.can_delete);
    let renamed = backend
        .rename_calendar(RenameCalendarRequest {
            calendar_id: "work".into(),
            title: "Work Renamed".into(),
        })
        .await
        .unwrap();
    assert_eq!(renamed.title, "Work Renamed");
    assert!(matches!(
        backend
            .rename_calendar(RenameCalendarRequest {
                calendar_id: "holidays".into(),
                title: "Nope".into(),
            })
            .await,
        Err(BackendError::Calendar(CalendarError::CannotModifyMetadata))
    ));
}

#[tokio::test]
async fn changes_writable_calendar_color_deterministically() {
    let backend = MockBackend::seeded();
    let updated = backend
        .set_calendar_color(SetCalendarColorRequest {
            calendar_id: "work".into(),
            color: "#336699".into(),
        })
        .await
        .unwrap();
    assert_eq!(updated.color, "#336699");
    assert!(matches!(
        backend
            .set_calendar_color(SetCalendarColorRequest {
                calendar_id: "holidays".into(),
                color: "#336699".into(),
            })
            .await,
        Err(BackendError::Calendar(CalendarError::CannotModifyMetadata))
    ));
    assert!(matches!(
        backend
            .set_calendar_color(SetCalendarColorRequest {
                calendar_id: "work".into(),
                color: "blue".into(),
            })
            .await,
        Err(BackendError::Calendar(CalendarError::InvalidColor))
    ));
}

#[tokio::test]
async fn rejects_signed_hex_colors() {
    let backend = MockBackend::seeded();
    assert!(matches!(
        backend
            .set_calendar_color(SetCalendarColorRequest {
                calendar_id: "work".into(),
                color: "#+f+f+f".into(),
            })
            .await,
        Err(BackendError::Calendar(CalendarError::InvalidColor))
    ));
    assert!(!is_hex_color("#+f+f+f"));
    assert!(is_hex_color("#336699"));
}

#[tokio::test]
async fn deletes_only_explicitly_deletable_calendars() {
    let backend = MockBackend::seeded();
    let deleted = backend
        .delete_calendar(DeleteCalendarRequest {
            calendar_id: "calendar-delete-test".into(),
        })
        .await
        .unwrap();
    assert_eq!(deleted.calendar_id, "calendar-delete-test");
    assert!(
        !backend
            .calendars()
            .await
            .unwrap()
            .iter()
            .any(|calendar| calendar.id == "calendar-delete-test")
    );
    assert!(matches!(
        backend
            .delete_calendar(DeleteCalendarRequest {
                calendar_id: "holidays".into(),
            })
            .await,
        Err(BackendError::Calendar(CalendarError::CannotDelete))
    ));
    assert!(matches!(
        backend
            .delete_calendar(DeleteCalendarRequest {
                calendar_id: "missing".into(),
            })
            .await,
        Err(BackendError::Calendar(CalendarError::NotFound))
    ));
}

#[tokio::test]
async fn creates_calendar_and_exposes_it_in_subsequent_metadata() {
    let backend = MockBackend::seeded();
    let created = backend
        .create_calendar(CreateCalendarRequest {
            title: "Created in Mock".into(),
            color: "#336699".into(),
            source_id: "mock-work".into(),
        })
        .await
        .unwrap();
    assert_eq!(created.id, "calendar-test-created-1");
    assert!(
        backend
            .calendars()
            .await
            .unwrap()
            .iter()
            .any(|calendar| calendar.id == created.id)
    );
    assert!(matches!(
        backend
            .create_calendar(CreateCalendarRequest {
                title: "Denied".into(),
                color: "#336699".into(),
                source_id: "mock-denied".into(),
            })
            .await,
        Err(BackendError::Calendar(CalendarError::PermissionDenied))
    ));
}

#[tokio::test]
async fn reports_full_access_for_a_status_query_and_for_an_access_request() {
    let backend = MockBackend::seeded();

    assert_eq!(
        backend.authorization_status().await.unwrap(),
        AuthorizationStatus::FullAccess
    );
    assert_eq!(
        backend.request_access().await.unwrap(),
        AuthorizationStatus::FullAccess
    );
}

#[tokio::test]
async fn the_default_backend_holds_the_seeded_calendars() {
    let default_ids = MockBackend::default()
        .calendars()
        .await
        .unwrap()
        .into_iter()
        .map(|calendar| calendar.id)
        .collect::<Vec<_>>();
    let seeded_ids = MockBackend::seeded()
        .calendars()
        .await
        .unwrap()
        .into_iter()
        .map(|calendar| calendar.id)
        .collect::<Vec<_>>();

    assert!(!seeded_ids.is_empty());
    assert_eq!(default_ids, seeded_ids);
}
