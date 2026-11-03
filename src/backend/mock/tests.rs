use super::MockBackend;
use super::calendar_backend::is_hex_color;
use super::seed::fixture_start;
use crate::backend::{BackendError, CalendarBackend};
use crate::model::{
    AlarmMutation, AuthorizationStatus, CalendarDateRange, CalendarError, CreateCalendarRequest,
    DeleteCalendarRequest, EventDraft, EventMutationTarget, EventSpan, EventTimeInput,
    EventTimeMutation, FetchRequest, InstantRange, InvitationResponse, InvitationStatus,
    RecurrenceFrequency, RecurrenceRule, RenameCalendarRequest, SetCalendarColorRequest,
};
use chrono::{Duration, Local, NaiveDate, TimeZone, Utc};

#[tokio::test]
async fn weekly_stand_up_stores_the_weekday_code_that_the_form_reads() {
    // 2026-01-14 is a Wednesday.
    let today = NaiveDate::from_ymd_opt(2026, 1, 14).unwrap();
    let backend = MockBackend::seeded_at(today);
    let start = today.and_hms_opt(0, 0, 0).unwrap().and_utc();
    let events = backend
        .events(start - Duration::days(1), start + Duration::days(2), &[])
        .await
        .unwrap();
    let standup = events
        .iter()
        .find(|event| event.title == "Team stand-up")
        .unwrap();
    assert_eq!(standup.recurrence[0].days_of_week, ["WE"]);
}

#[tokio::test]
async fn supports_crud_without_eventkit() {
    let backend = MockBackend::seeded();
    let mut draft = EventDraft::new("work".into(), Local::now().date_naive());
    draft.title = "Test event".into();
    let created = backend.create_event(draft).await.unwrap();
    assert!(
        backend
            .events(
                created.start - Duration::hours(1),
                created.end + Duration::hours(1),
                &[]
            )
            .await
            .unwrap()
            .iter()
            .any(|event| event.id == created.id)
    );
    backend
        .delete_event(
            EventMutationTarget {
                provider_id: created.provider_id.clone().unwrap(),
                calendar_id: created.calendar_id.clone(),
                occurrence_start: created.start,
            },
            EventSpan::ThisEvent,
        )
        .await
        .unwrap();
    assert_eq!(backend.last_delete_span(), Some(EventSpan::ThisEvent));
}

#[tokio::test]
async fn creates_all_day_events_from_floating_dates_without_utc_input() {
    let backend = MockBackend::seeded();
    let mut draft = EventDraft::new("work".into(), NaiveDate::from_ymd_opt(2026, 9, 10).unwrap());
    draft.title = "All-day test".into();
    draft.time = EventTimeInput::all_day(
        NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
    )
    .unwrap();
    let created = backend.create_event(draft).await.unwrap();
    assert_eq!(
        backend.last_created_time(),
        Some(EventTimeInput::AllDay {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
        })
    );
    assert_eq!(
        created.all_day_date_range(),
        Some((
            NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
        ))
    );
}

#[tokio::test]
async fn preserves_future_event_span_for_recurring_mutation_requests() {
    let backend = MockBackend::seeded();
    let mut draft = EventDraft::new("work".into(), Local::now().date_naive());
    draft.title = "Recurring test".into();
    let created = backend.create_event(draft).await.unwrap();
    let mut update = EventDraft::new("work".into(), Local::now().date_naive());
    update.id = Some(created.id);
    update.title = "Recurring test updated".into();
    backend
        .update_event(
            update,
            EventSpan::FutureEvents,
            AlarmMutation::Replace(vec![]),
            EventTimeMutation::ReplaceLegacy,
        )
        .await
        .unwrap();
    assert_eq!(backend.last_update_span(), Some(EventSpan::FutureEvents));
}

#[tokio::test]
async fn recurring_all_day_mutation_scopes_preserve_trusted_date_identity() {
    let backend = MockBackend::seeded();
    let start = NaiveDate::from_ymd_opt(2026, 3, 28).unwrap();
    let end = NaiveDate::from_ymd_opt(2026, 3, 31).unwrap();
    let mut draft = EventDraft::new("personal".into(), start);
    draft.title = "Recurring all-day".into();
    draft.time = EventTimeInput::all_day(start, end).unwrap();
    draft.recurrence = vec![RecurrenceRule {
        frequency: RecurrenceFrequency::Weekly,
        interval: 1,
        days_of_week: vec![],
        occurrence_count: None,
        end_date: None,
    }];
    let created = backend.create_event(draft).await.unwrap();

    for span in [EventSpan::ThisEvent, EventSpan::FutureEvents] {
        let mut update = EventDraft::new(created.calendar_id.clone(), start);
        update.id = Some(created.id.clone());
        update.title = format!("Recurring all-day {span:?}");
        update.recurrence = created.recurrence.clone();
        let updated = backend
            .update_event(
                update,
                span,
                AlarmMutation::Preserve,
                EventTimeMutation::Preserve,
            )
            .await
            .unwrap();
        assert_eq!(updated.all_day_date_range(), Some((start, end)));
        assert!(updated.has_recurrence);
        assert_eq!(backend.last_update_span(), Some(span));
    }
}

#[tokio::test]
async fn preserves_existing_alarms_when_an_update_requests_preservation() {
    let backend = MockBackend::seeded();
    let event = backend
        .events(
            Utc::now() - Duration::days(1),
            Utc::now() + Duration::days(1),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == "mock-standup")
        .unwrap();
    let mut draft = EventDraft::new(event.calendar_id.clone(), Local::now().date_naive());
    draft.id = Some(event.id.clone());
    draft.title = "Renamed stand-up".into();
    draft.time = EventTimeInput::timed(event.start, event.end).unwrap();
    draft.alarms = vec![];
    let updated = backend
        .update_event(
            draft,
            EventSpan::ThisEvent,
            AlarmMutation::Preserve,
            EventTimeMutation::ReplaceLegacy,
        )
        .await
        .unwrap();
    assert_eq!(updated.alarms, event.alarms);
}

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

#[test]
fn fixture_start_falls_back_to_utc_in_a_dst_gap_or_overlap() {
    let zone = chrono_tz::America::Santiago;
    let at = |year, month, day, hour| {
        NaiveDate::from_ymd_opt(year, month, day)
            .unwrap()
            .and_hms_opt(hour, 0, 0)
            .unwrap()
    };
    // 2024-09-08 00:00 is in the DST gap, 2024-04-06 23:00 occurs twice.
    for naive in [at(2024, 9, 8, 0), at(2024, 4, 6, 23)] {
        assert!(zone.from_local_datetime(&naive).single().is_none());
        assert_eq!(fixture_start(&zone, naive), naive.and_utc());
    }
    // A normal hour converts from local time (UTC-3 in the southern summer).
    assert_eq!(
        fixture_start(&zone, at(2024, 12, 1, 9)),
        Utc.with_ymd_and_hms(2024, 12, 1, 12, 0, 0).unwrap()
    );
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
async fn exposes_trusted_and_legacy_all_day_fixture_metadata() {
    let backend = MockBackend::seeded();
    let events = backend
        .events(
            "2025-01-01T00:00:00Z".parse().unwrap(),
            "2027-01-01T00:00:00Z".parse().unwrap(),
            &[],
        )
        .await
        .unwrap();
    let one_day = events
        .iter()
        .find(|event| event.id == "mock-all-day-one")
        .unwrap();
    assert_eq!(
        one_day.all_day_date_range(),
        Some((
            NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
        ))
    );
    let multi_day = events
        .iter()
        .find(|event| event.id == "mock-all-day-multi")
        .unwrap();
    assert_eq!(
        multi_day.all_day_date_range(),
        Some((
            NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
        ))
    );
    assert_eq!(
        events
            .iter()
            .find(|event| event.id == "mock-all-day-legacy")
            .unwrap()
            .all_day_date_range(),
        None
    );
    assert!(events.iter().any(|event| {
        !event.all_day
            && event.all_day_start_date.is_none()
            && event.all_day_end_date_exclusive.is_none()
    }));
}

/// Gives the IDs of the seeded events in a UTC range.
async fn seeded_ids(start: &str, end: &str) -> Vec<String> {
    MockBackend::seeded()
        .events(start.parse().unwrap(), end.parse().unwrap(), &[])
        .await
        .unwrap()
        .into_iter()
        .map(|event| event.id)
        .collect()
}

#[tokio::test]
async fn all_day_fetch_follows_the_dates_and_not_the_shifted_instants() {
    // The shifted instants cover 2026-09-09, but the trusted dates cover only 2026-09-10.
    let day_before = seeded_ids("2026-09-09T00:00:00Z", "2026-09-10T00:00:00Z").await;
    assert!(
        !day_before.iter().any(|id| id == "mock-all-day-shifted"),
        "{day_before:?}"
    );
    let own_day = seeded_ids("2026-09-10T00:00:00Z", "2026-09-11T00:00:00Z").await;
    assert!(
        own_day.iter().any(|id| id == "mock-all-day-shifted"),
        "{own_day:?}"
    );
}

#[tokio::test]
async fn all_day_fetch_keeps_the_last_local_day_east_of_utc() {
    // A Europe/Berlin day view of 2026-09-10 ends at 22:00 UTC on that date.
    let berlin_day = seeded_ids("2026-09-09T22:00:00Z", "2026-09-10T22:00:00Z").await;
    assert!(
        berlin_day.iter().any(|id| id == "mock-all-day-one"),
        "{berlin_day:?}"
    );
}

#[tokio::test]
async fn all_day_fetch_uses_the_requested_calendar_dates() {
    let request = FetchRequest {
        instant_range: InstantRange {
            start: "2026-09-10T22:00:00Z".parse().unwrap(),
            end: "2026-09-11T22:00:00Z".parse().unwrap(),
        },
        all_day_range: Some(CalendarDateRange {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 12).unwrap(),
        }),
    };
    let ids = MockBackend::seeded()
        .fetch_events(request, &[])
        .await
        .unwrap()
        .into_iter()
        .map(|event| event.id)
        .collect::<Vec<_>>();
    // The instants touch 2026-09-10 in UTC, but the requested dates start on 2026-09-11.
    assert!(!ids.iter().any(|id| id == "mock-all-day-one"), "{ids:?}");
    assert!(ids.iter().any(|id| id == "mock-all-day-multi"), "{ids:?}");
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

#[tokio::test]
async fn update_of_an_unknown_event_reports_not_found() {
    let backend = MockBackend::seeded();
    let mut update = EventDraft::new("work".into(), NaiveDate::from_ymd_opt(2026, 9, 10).unwrap());
    update.id = Some("no-such-event".into());

    let error = backend
        .update_event(
            update,
            EventSpan::ThisEvent,
            AlarmMutation::Preserve,
            EventTimeMutation::Preserve,
        )
        .await
        .unwrap_err();

    assert!(
        matches!(&error, BackendError::NotFound(id) if id == "no-such-event"),
        "{error:?}"
    );
}

#[tokio::test]
async fn invitation_responses_set_the_matching_status_and_notify_once() {
    let backend = MockBackend::seeded();
    let mut draft = EventDraft::new("work".into(), NaiveDate::from_ymd_opt(2026, 9, 10).unwrap());
    draft.title = "Invitation".into();
    let created = backend.create_event(draft).await.unwrap();
    let mut changes = backend.subscribe_changes();

    for (response, expected) in [
        (InvitationResponse::Accept, InvitationStatus::Accepted),
        (InvitationResponse::Decline, InvitationStatus::Declined),
        (InvitationResponse::Maybe, InvitationStatus::Tentative),
    ] {
        backend
            .respond_to_invitation(&created.id, response)
            .await
            .unwrap();

        assert_eq!(changes.try_recv(), Ok(()));
        assert!(changes.try_recv().is_err());
        let start = created.start - Duration::hours(1);
        let events = backend
            .events(start, created.end + Duration::hours(1), &[])
            .await
            .unwrap();
        let stored = events.iter().find(|event| event.id == created.id).unwrap();
        assert_eq!(stored.invitation_status, expected);
    }
}

#[tokio::test]
async fn invitation_response_for_an_unknown_event_reports_not_found_without_a_notification() {
    let backend = MockBackend::seeded();
    let mut changes = backend.subscribe_changes();

    let error = backend
        .respond_to_invitation("no-such-event", InvitationResponse::Accept)
        .await
        .unwrap_err();

    assert!(
        matches!(&error, BackendError::NotFound(id) if id == "no-such-event"),
        "{error:?}"
    );
    assert!(changes.try_recv().is_err());
}

#[tokio::test]
async fn created_attendees_start_as_pending_required_persons() {
    let backend = MockBackend::seeded();
    let mut draft = EventDraft::new("work".into(), NaiveDate::from_ymd_opt(2026, 9, 10).unwrap());
    draft.title = "Attendees".into();
    draft.attendees = vec!["anna@example.com".into(), "ben@example.com".into()];

    let created = backend.create_event(draft).await.unwrap();

    assert_eq!(created.attendees.len(), 2);
    for (attendee, email) in created
        .attendees
        .iter()
        .zip(["anna@example.com", "ben@example.com"])
    {
        assert_eq!(attendee.email, email);
        assert_eq!(attendee.name, "");
        assert_eq!(attendee.status, InvitationStatus::Pending);
        assert!(!attendee.is_current_user);
        assert_eq!(attendee.role, "required");
        assert_eq!(attendee.participant_type, "person");
        assert_eq!(attendee.schedule_status, "pending");
    }
}

#[tokio::test]
async fn a_legacy_all_day_update_stores_the_instants_without_floating_dates() {
    let backend = MockBackend::seeded();
    let date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    let mut draft = EventDraft::new("work".into(), date);
    draft.title = "Timed".into();
    let created = backend.create_event(draft).await.unwrap();
    let mut update = EventDraft::new("work".into(), date);
    update.id = created.provider_id.clone();
    update.title = "Legacy all-day".into();
    let start = Utc.with_ymd_and_hms(2026, 9, 10, 0, 0, 0).unwrap();
    let end = Utc.with_ymd_and_hms(2026, 9, 11, 0, 0, 0).unwrap();
    update.time = EventTimeInput::LegacyAllDayUnknown { start, end };

    let updated = backend
        .update_event(
            update,
            EventSpan::ThisEvent,
            AlarmMutation::Replace(vec![]),
            EventTimeMutation::ReplaceLegacy,
        )
        .await
        .unwrap();

    assert!(updated.all_day);
    assert_eq!((updated.start, updated.end), (start, end));
    assert_eq!(updated.all_day_start_date, None);
    assert_eq!(updated.all_day_end_date_exclusive, None);
}

#[tokio::test]
async fn a_change_notification_reaches_a_subscriber() {
    let backend = MockBackend::seeded();
    let mut changes = backend.subscribe_changes();
    assert!(changes.try_recv().is_err());

    backend.notify_change_for_test();

    assert_eq!(changes.try_recv(), Ok(()));
}

#[tokio::test]
async fn an_update_records_its_time_mutation() {
    let backend = MockBackend::seeded();
    let date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    let mut draft = EventDraft::new("work".into(), date);
    draft.title = "Mutation".into();
    let created = backend.create_event(draft.clone()).await.unwrap();
    assert_eq!(backend.last_update_time_mutation(), None);
    draft.id = created.provider_id;

    backend
        .update_event(
            draft,
            EventSpan::ThisEvent,
            AlarmMutation::Preserve,
            EventTimeMutation::ReplaceLegacy,
        )
        .await
        .unwrap();

    assert_eq!(
        backend.last_update_time_mutation(),
        Some(EventTimeMutation::ReplaceLegacy)
    );
}
