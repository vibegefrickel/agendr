mod error;
mod eventkit;
mod mock;
mod offline;

pub use error::{BackendError, ProtocolError};
pub use eventkit::{EventKitBackend, IPC_PROTOCOL_VERSION, resolve_service, service_search_paths};
pub use mock::MockBackend;
pub use offline::OfflineBackend;

use crate::model::{
    AlarmMutation, AuthorizationStatus, CalendarCapabilities, CalendarInfo, CalendarSource,
    CreateCalendarRequest, CreateCalendarResponse, DeleteCalendarRequest, DeleteCalendarResponse,
    Event, EventDraft, EventMutationTarget, EventSpan, EventTimeMutation, FetchRequest,
    InvitationResponse, RenameCalendarRequest, RenameCalendarResponse, SetCalendarColorRequest,
    SetCalendarColorResponse,
};
use async_trait::async_trait;
use chrono::{DateTime, Utc};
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
