use super::*;
use crate::model::Attendee;
use crate::test_time::EventsInRange as _;
use crate::test_time::utc;
use jiff::{SignedDuration, Timestamp, civil::date, tz::TimeZone};

#[tokio::test]
async fn weekly_stand_up_stores_the_weekday_code_that_the_form_reads() {
    // 2026-01-14 is a Wednesday.
    let today = date(2026, 1, 14);
    let backend = MockBackend::seeded_at(today);
    let start = today
        .at(0, 0, 0, 0)
        .to_zoned_datetime(TimeZone::UTC)
        .unwrap()
        .timestamp();
    let events = backend
        .events(
            start - SignedDuration::from_hours(24),
            start + SignedDuration::from_hours(2 * 24),
            &[],
        )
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
    let mut draft = EventDraft::new_fixed("work".into(), date(2026, 9, 10));
    draft.title = "Test event".into();
    let created = backend.create_event(draft).await.unwrap();
    assert!(
        backend
            .events(
                created.start - SignedDuration::from_hours(1),
                created.end + SignedDuration::from_hours(1),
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
    let mut draft = EventDraft::new_fixed("work".into(), date(2026, 9, 10));
    draft.title = "All-day test".into();
    draft.time = EventTimeInput::all_day(date(2026, 9, 10), date(2026, 9, 13)).unwrap();
    let created = backend.create_event(draft).await.unwrap();
    assert_eq!(
        backend.last_created_time(),
        Some(EventTimeInput::AllDay {
            start_date: date(2026, 9, 10),
            end_date_exclusive: date(2026, 9, 13),
        })
    );
    assert_eq!(
        created.all_day_date_range(),
        Some((date(2026, 9, 10), date(2026, 9, 13),))
    );
}

#[tokio::test]
async fn preserves_future_event_span_for_recurring_mutation_requests() {
    let backend = MockBackend::seeded();
    let mut draft = EventDraft::new_fixed("work".into(), date(2026, 9, 10));
    draft.title = "Recurring test".into();
    let created = backend.create_event(draft).await.unwrap();
    let mut update = EventDraft::new_fixed("work".into(), date(2026, 9, 10));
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
    let start = date(2026, 3, 28);
    let end = date(2026, 3, 31);
    let mut draft = EventDraft::new_fixed("personal".into(), start);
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
        let mut update = EventDraft::new_fixed(created.calendar_id.clone(), start);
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
            Timestamp::now() - SignedDuration::from_hours(24),
            Timestamp::now() + SignedDuration::from_hours(24),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| event.id == "mock-standup")
        .unwrap();
    let mut draft = EventDraft::new_fixed(event.calendar_id.clone(), date(2026, 9, 10));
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
async fn an_update_keeps_the_organizer_and_the_attendees() {
    let backend = MockBackend::seeded();
    let mut draft = EventDraft::new_fixed("work".into(), date(2026, 9, 10));
    draft.title = "Planning".into();
    let mut meeting = backend.create_event(draft.clone()).await.unwrap();
    let organizer = Attendee {
        name: "Organizer".into(),
        email: "organizer@example.com".into(),
        ..Attendee::default()
    };
    meeting.organizer = Some(organizer.clone());
    meeting.attendees = vec![organizer];
    meeting.invitation_status = InvitationStatus::Accepted;
    backend.set_events_for_test(vec![meeting.clone()]);
    draft.id = Some(meeting.id.clone());
    draft.title = "Moved planning".into();
    let updated = backend
        .update_event(
            draft,
            EventSpan::ThisEvent,
            AlarmMutation::Preserve,
            EventTimeMutation::Preserve,
        )
        .await
        .unwrap();
    assert_eq!(updated.organizer, meeting.organizer);
    assert_eq!(updated.attendees, meeting.attendees);
    assert_eq!(updated.invitation_status, InvitationStatus::Accepted);
}

#[tokio::test]
async fn update_of_an_unknown_event_reports_not_found() {
    let backend = MockBackend::seeded();
    let mut update = EventDraft::new_fixed("work".into(), date(2026, 9, 10));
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
    let date = date(2026, 9, 10);
    let mut draft = EventDraft::new_fixed("work".into(), date);
    draft.title = "Timed".into();
    let created = backend.create_event(draft).await.unwrap();
    let mut update = EventDraft::new_fixed("work".into(), date);
    update.id = created.provider_id.clone();
    update.title = "Legacy all-day".into();
    let start = utc(2026, 9, 10, 0, 0, 0);
    let end = utc(2026, 9, 11, 0, 0, 0);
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
    let date = date(2026, 9, 10);
    let mut draft = EventDraft::new_fixed("work".into(), date);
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
