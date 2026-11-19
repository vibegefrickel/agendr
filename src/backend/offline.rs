use super::{BackendError, BackendState, CalendarBackend};
use crate::channel::SendOrDrop as _;
use crate::model::{
    AlarmMutation, AuthorizationStatus, CalendarCapabilities, CalendarInfo, CalendarSource,
    CreateCalendarRequest, CreateCalendarResponse, DeleteCalendarRequest, DeleteCalendarResponse,
    Event, EventDraft, EventMutationTarget, EventSpan, EventTimeMutation, InvitationResponse,
    RenameCalendarRequest, RenameCalendarResponse, SetCalendarColorRequest,
    SetCalendarColorResponse,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use tokio::sync::broadcast;

/// The backend when the helper cannot start. Each call fails with the reason.
#[derive(Debug)]
pub struct OfflineBackend {
    reason: String,
    changes: broadcast::Sender<()>,
}

impl OfflineBackend {
    /// An offline backend whose errors carry `reason`.
    pub fn new(reason: impl Into<String>) -> Self {
        let (changes, _) = broadcast::channel(1);
        Self {
            reason: reason.into(),
            changes,
        }
    }

    fn error(&self) -> BackendError {
        BackendError::Unavailable(self.reason.clone())
    }
}

#[async_trait]
impl CalendarBackend for OfflineBackend {
    async fn authorization_status(&self) -> Result<AuthorizationStatus, BackendError> {
        Err(self.error())
    }
    async fn request_access(&self) -> Result<AuthorizationStatus, BackendError> {
        Err(self.error())
    }
    async fn calendars(&self) -> Result<Vec<CalendarInfo>, BackendError> {
        Err(self.error())
    }
    async fn calendar_capabilities(&self) -> Result<CalendarCapabilities, BackendError> {
        Err(self.error())
    }
    async fn calendar_sources(&self) -> Result<Vec<CalendarSource>, BackendError> {
        Err(self.error())
    }
    async fn create_calendar(
        &self,
        _: CreateCalendarRequest,
    ) -> Result<CreateCalendarResponse, BackendError> {
        Err(self.error())
    }
    async fn rename_calendar(
        &self,
        _: RenameCalendarRequest,
    ) -> Result<RenameCalendarResponse, BackendError> {
        Err(self.error())
    }
    async fn set_calendar_color(
        &self,
        _: SetCalendarColorRequest,
    ) -> Result<SetCalendarColorResponse, BackendError> {
        Err(self.error())
    }
    async fn delete_calendar(
        &self,
        _: DeleteCalendarRequest,
    ) -> Result<DeleteCalendarResponse, BackendError> {
        Err(self.error())
    }
    async fn events(
        &self,
        _: DateTime<Utc>,
        _: DateTime<Utc>,
        _: &[String],
    ) -> Result<Vec<Event>, BackendError> {
        Err(self.error())
    }
    async fn create_event(&self, _: EventDraft) -> Result<Event, BackendError> {
        Err(self.error())
    }
    async fn update_event(
        &self,
        _: EventDraft,
        _: EventSpan,
        _: AlarmMutation,
        _: EventTimeMutation,
    ) -> Result<Event, BackendError> {
        Err(self.error())
    }
    async fn delete_event(&self, _: EventMutationTarget, _: EventSpan) -> Result<(), BackendError> {
        Err(self.error())
    }
    async fn respond_to_invitation(
        &self,
        _: &str,
        _: InvitationResponse,
    ) -> Result<(), BackendError> {
        Err(self.error())
    }
    fn subscribe_changes(&self) -> broadcast::Receiver<()> {
        self.changes.subscribe()
    }
    /// Gives each subscriber its own channel, so that a late subscriber also sees the fixed state.
    fn subscribe_backend_state(&self) -> broadcast::Receiver<BackendState> {
        // The offline state never changes. The sender drops at the end of this function,
        // so the receiver reads `Disconnected` once and then `Closed`.
        let (states, receiver) = broadcast::channel(1);
        states.send_or_drop(BackendState::Disconnected);
        receiver
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FetchRequest, InstantRange};
    use chrono::NaiveDate;

    /// The reason text that each offline call must carry in its error.
    const REASON: &str = "helper not found: /missing/agendr-service";

    /// Asserts that `result` is the `Unavailable` error with the offline reason.
    fn assert_offline<T: std::fmt::Debug>(operation: &str, result: Result<T, BackendError>) {
        match result {
            Err(BackendError::Unavailable(reason)) => assert_eq!(reason, REASON, "{operation}"),
            other => panic!("{operation}: expected Unavailable, got {other:?}"),
        }
    }

    /// A provider target for the event mutations.
    fn target() -> EventMutationTarget {
        EventMutationTarget {
            provider_id: "provider-1".into(),
            calendar_id: "calendar-1".into(),
            occurrence_start: "2026-03-29T01:30:00Z".parse().unwrap(),
        }
    }

    /// A draft that is valid, so that only the offline state can reject it.
    fn draft() -> EventDraft {
        EventDraft::new(
            "calendar-1".into(),
            NaiveDate::from_ymd_opt(2026, 3, 29).unwrap(),
        )
    }

    #[tokio::test]
    async fn offline_backend_reports_unavailable_with_its_reason_for_every_read() {
        let backend = OfflineBackend::new(REASON);
        let start = "2026-03-29T00:00:00Z".parse().unwrap();
        let end = "2026-03-30T00:00:00Z".parse().unwrap();
        assert_offline("authorization", backend.authorization_status().await);
        assert_offline("access", backend.request_access().await);
        assert_offline("calendars", backend.calendars().await);
        assert_offline("capabilities", backend.calendar_capabilities().await);
        assert_offline("sources", backend.calendar_sources().await);
        assert_offline("events", backend.events(start, end, &[]).await);
        assert_offline(
            "fetch_events",
            backend
                .fetch_events(
                    FetchRequest {
                        instant_range: InstantRange { start, end },
                        all_day_range: None,
                    },
                    &["calendar-1".into()],
                )
                .await,
        );
    }

    #[tokio::test]
    async fn offline_backend_reports_unavailable_for_every_calendar_write() {
        let backend = OfflineBackend::new(REASON);
        assert_offline(
            "create",
            backend
                .create_calendar(CreateCalendarRequest {
                    title: "Büro 🗓".into(),
                    color: "#FF0000".into(),
                    source_id: "source-1".into(),
                })
                .await,
        );
        assert_offline(
            "rename",
            backend
                .rename_calendar(RenameCalendarRequest {
                    calendar_id: "calendar-1".into(),
                    title: "Grüße".into(),
                })
                .await,
        );
        assert_offline(
            "color",
            backend
                .set_calendar_color(SetCalendarColorRequest {
                    calendar_id: "calendar-1".into(),
                    color: "#00FF00".into(),
                })
                .await,
        );
        assert_offline(
            "delete",
            backend
                .delete_calendar(DeleteCalendarRequest {
                    calendar_id: "calendar-1".into(),
                })
                .await,
        );
    }

    #[tokio::test]
    async fn offline_backend_reports_unavailable_for_every_event_write() {
        let backend = OfflineBackend::new(REASON);
        assert_offline("create", backend.create_event(draft()).await);
        assert_offline(
            "update",
            backend
                .update_event(
                    draft(),
                    EventSpan::FutureEvents,
                    AlarmMutation::Preserve,
                    EventTimeMutation::Preserve,
                )
                .await,
        );
        assert_offline(
            "delete",
            backend.delete_event(target(), EventSpan::ThisEvent).await,
        );
        for response in [
            InvitationResponse::Accept,
            InvitationResponse::Decline,
            InvitationResponse::Maybe,
        ] {
            assert_offline(
                "invitation",
                backend.respond_to_invitation("event-1", response).await,
            );
        }
    }

    #[test]
    fn offline_backend_accepts_an_empty_reason() {
        let error = OfflineBackend::new("").error();
        assert_eq!(error.to_string(), "calendar service is unavailable: ");
    }

    #[test]
    fn offline_backend_never_announces_a_change() {
        let backend = OfflineBackend::new(REASON);
        let mut changes = backend.subscribe_changes();
        assert_eq!(
            changes.try_recv(),
            Err(broadcast::error::TryRecvError::Empty)
        );
    }

    #[test]
    fn offline_backend_announces_disconnected_to_a_state_subscriber() {
        let backend = OfflineBackend::new(REASON);
        let mut states = backend.subscribe_backend_state();
        assert_eq!(states.try_recv(), Ok(BackendState::Disconnected));
        assert_eq!(
            states.try_recv(),
            Err(broadcast::error::TryRecvError::Closed)
        );
        let mut late = backend.subscribe_backend_state();
        assert_eq!(late.try_recv(), Ok(BackendState::Disconnected));
    }
}
