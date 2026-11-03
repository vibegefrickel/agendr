mod eventkit;
mod mock;

pub use eventkit::{EventKitBackend, IPC_PROTOCOL_VERSION, resolve_service, service_search_paths};
pub use mock::MockBackend;

use crate::channel::SendOrDrop as _;
use crate::model::{
    AlarmMutation, AuthorizationStatus, CalendarCapabilities, CalendarError, CalendarInfo,
    CalendarSource, CreateCalendarRequest, CreateCalendarResponse, DeleteCalendarRequest,
    DeleteCalendarResponse, Event, EventDraft, EventMutationTarget, EventSpan, EventTimeMutation,
    FetchRequest, InvitationResponse, RenameCalendarRequest, RenameCalendarResponse,
    SetCalendarColorRequest, SetCalendarColorResponse,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
use thiserror::Error;
use tokio::sync::broadcast;

/// The connection state of the helper, which the footer and the worker show and react to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendState {
    Starting,
    Connected,
    Disconnected,
    Restarting,
    PermissionDenied,
    ProtocolMismatch,
    Failed,
}

/// A failed backend call. The `Display` text goes to the status line.
#[derive(Debug, Error)]
pub enum BackendError {
    #[error("calendar operation rejected: {0:?}")]
    Calendar(CalendarError),
    #[error("calendar permission was denied")]
    PermissionDenied,
    #[error("calendar item was not found: {0}")]
    NotFound(String),
    #[error("invalid calendar data: {0}")]
    Invalid(String),
    #[error("operation is not supported by EventKit: {0}")]
    Unsupported(String),
    #[error("calendar service is unavailable: {0}")]
    Unavailable(String),
    #[error("calendar service helper exited")]
    HelperExited,
    #[error("calendar service timed out: {0}")]
    Timeout(String),
    #[error("calendar IPC protocol error: {0}")]
    Protocol(ProtocolError),
    #[error("calendar service error: {0}")]
    Service(String),
}

/// A fault of the IPC transport, apart from the calendar errors. It never shows helper output.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum ProtocolError {
    #[error("malformed JSON response")]
    MalformedJson,
    #[error("unknown message schema")]
    UnknownMessageSchema,
    #[error("{}", version_mismatch_text(*.expected, *.received))]
    VersionMismatch {
        expected: u64,
        received: Option<u64>,
    },
}

/// Names the protocol of each side and the repair, without Rust debug text.
fn version_mismatch_text(expected: u64, received: Option<u64>) -> String {
    let helper = received.map_or_else(
        || "The helper sends no protocol version.".to_owned(),
        |received| format!("The helper speaks protocol {received}."),
    );
    format!("{helper} agendr needs protocol {expected}. Run `just build` or reinstall agendr.")
}

/// The calendar store of the app. All calendar access of the Rust code goes through this trait.
#[async_trait]
pub trait CalendarBackend: Send + Sync {
    async fn authorization_status(&self) -> Result<AuthorizationStatus, BackendError>;
    async fn request_access(&self) -> Result<AuthorizationStatus, BackendError>;
    async fn calendars(&self) -> Result<Vec<CalendarInfo>, BackendError>;
    async fn calendar_capabilities(&self) -> Result<CalendarCapabilities, BackendError>;
    async fn calendar_sources(&self) -> Result<Vec<CalendarSource>, BackendError>;
    async fn create_calendar(
        &self,
        request: CreateCalendarRequest,
    ) -> Result<CreateCalendarResponse, BackendError>;
    async fn rename_calendar(
        &self,
        request: RenameCalendarRequest,
    ) -> Result<RenameCalendarResponse, BackendError>;
    async fn set_calendar_color(
        &self,
        request: SetCalendarColorRequest,
    ) -> Result<SetCalendarColorResponse, BackendError>;
    async fn delete_calendar(
        &self,
        request: DeleteCalendarRequest,
    ) -> Result<DeleteCalendarResponse, BackendError>;
    async fn events(
        &self,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        calendar_ids: &[String],
    ) -> Result<Vec<Event>, BackendError>;
    /// Fetches with the dates of the request. The default uses only the instant range.
    async fn fetch_events(
        &self,
        request: FetchRequest,
        calendar_ids: &[String],
    ) -> Result<Vec<Event>, BackendError> {
        self.events(
            request.instant_range.start,
            request.instant_range.end,
            calendar_ids,
        )
        .await
    }
    async fn create_event(&self, event: EventDraft) -> Result<Event, BackendError>;
    async fn update_event(
        &self,
        event: EventDraft,
        span: EventSpan,
        alarms: AlarmMutation,
        time_mutation: EventTimeMutation,
    ) -> Result<Event, BackendError>;
    async fn delete_event(
        &self,
        target: EventMutationTarget,
        span: EventSpan,
    ) -> Result<(), BackendError>;
    async fn respond_to_invitation(
        &self,
        id: &str,
        response: InvitationResponse,
    ) -> Result<(), BackendError>;
    fn subscribe_changes(&self) -> broadcast::Receiver<()>;
    fn subscribe_backend_state(&self) -> broadcast::Receiver<BackendState>;
}

/// The backend when the helper cannot start. Each call fails with the reason.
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
    use crate::model::InstantRange;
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

    #[test]
    fn backend_errors_name_the_failed_part_without_helper_output() {
        let cases = [
            (
                BackendError::Calendar(CalendarError::ReadOnly),
                "calendar operation rejected: ReadOnly",
            ),
            (
                BackendError::PermissionDenied,
                "calendar permission was denied",
            ),
            (
                BackendError::NotFound("event-ü".into()),
                "calendar item was not found: event-ü",
            ),
            (
                BackendError::Invalid("bad".into()),
                "invalid calendar data: bad",
            ),
            (
                BackendError::Unsupported("span".into()),
                "operation is not supported by EventKit: span",
            ),
            (BackendError::HelperExited, "calendar service helper exited"),
            (
                BackendError::Timeout("events".into()),
                "calendar service timed out: events",
            ),
            (
                BackendError::Protocol(ProtocolError::MalformedJson),
                "calendar IPC protocol error: malformed JSON response",
            ),
            (
                BackendError::Service("🙈".into()),
                "calendar service error: 🙈",
            ),
        ];
        for (error, text) in cases {
            assert_eq!(error.to_string(), text);
        }
    }

    #[test]
    fn protocol_errors_name_both_versions_without_debug_text() {
        assert_eq!(
            ProtocolError::UnknownMessageSchema.to_string(),
            "unknown message schema"
        );
        assert_eq!(
            ProtocolError::VersionMismatch {
                expected: 2,
                received: Some(1),
            }
            .to_string(),
            "The helper speaks protocol 1. agendr needs protocol 2. Run `just build` or reinstall agendr."
        );
        assert_eq!(
            ProtocolError::VersionMismatch {
                expected: 2,
                received: None,
            }
            .to_string(),
            "The helper sends no protocol version. agendr needs protocol 2. Run `just build` or reinstall agendr."
        );
    }
}
