use super::*;
use jiff::{SignedDuration, civil::date};

#[tokio::test]
async fn invitation_responses_set_the_matching_status_and_notify_once() {
    let backend = MockBackend::seeded();
    let mut draft = EventDraft::new("work".into(), date(2026, 9, 10));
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
        let start = created.start - SignedDuration::from_hours(1);
        let events = backend
            .events(start, created.end + SignedDuration::from_hours(1), &[])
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
    let mut draft = EventDraft::new("work".into(), date(2026, 9, 10));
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
