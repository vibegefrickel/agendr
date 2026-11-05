use super::*;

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
