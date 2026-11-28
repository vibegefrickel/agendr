use super::*;
use jiff::civil::date;

#[tokio::test]
async fn created_attendees_start_as_pending_required_persons() {
    let backend = MockBackend::seeded();
    let mut draft = EventDraft::new_fixed("work".into(), date(2026, 9, 10));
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
