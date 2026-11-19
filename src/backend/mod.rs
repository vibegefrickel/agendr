//! The calendar backends behind one trait: the `EventKit` helper client, the demo data and the
//! offline fallback.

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
    /// The helper process is starting.
    Starting,
    /// The helper answers requests.
    Connected,
    /// The helper is not running.
    Disconnected,
    /// The binary starts the helper again after a fault.
    Restarting,
    /// The user did not allow calendar access.
    PermissionDenied,
    /// The helper speaks another protocol version.
    ProtocolMismatch,
    /// The helper failed.
    Failed,
}

/// The calendar store of the app. All calendar access of the Rust code goes through this trait.
#[async_trait]
pub trait CalendarBackend: Send + Sync {
    /// Reads the calendar permission state without a prompt.
    async fn authorization_status(&self) -> Result<AuthorizationStatus, BackendError>;
    /// Asks the user for calendar access.
    async fn request_access(&self) -> Result<AuthorizationStatus, BackendError>;
    /// Lists all calendars.
    async fn calendars(&self) -> Result<Vec<CalendarInfo>, BackendError>;
    /// Lists what the calendar store allows, for example the creation of a calendar.
    async fn calendar_capabilities(&self) -> Result<CalendarCapabilities, BackendError>;
    /// Lists the sources that can own a new calendar.
    async fn calendar_sources(&self) -> Result<Vec<CalendarSource>, BackendError>;
    /// Creates a calendar in a source.
    async fn create_calendar(
        &self,
        request: CreateCalendarRequest,
    ) -> Result<CreateCalendarResponse, BackendError>;
    /// Renames a calendar.
    async fn rename_calendar(
        &self,
        request: RenameCalendarRequest,
    ) -> Result<RenameCalendarResponse, BackendError>;
    /// Changes the color of a calendar.
    async fn set_calendar_color(
        &self,
        request: SetCalendarColorRequest,
    ) -> Result<SetCalendarColorResponse, BackendError>;
    /// Deletes a calendar and its events.
    async fn delete_calendar(
        &self,
        request: DeleteCalendarRequest,
    ) -> Result<DeleteCalendarResponse, BackendError>;
    /// Fetches the events in a UTC range from the calendars with the ids.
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
    /// Creates an event from a draft.
    async fn create_event(&self, event: EventDraft) -> Result<Event, BackendError>;
    /// Changes an event or a part of its series.
    async fn update_event(
        &self,
        event: EventDraft,
        span: EventSpan,
        alarms: AlarmMutation,
        time_mutation: EventTimeMutation,
    ) -> Result<Event, BackendError>;
    /// Removes an event or a part of its series.
    async fn delete_event(
        &self,
        target: EventMutationTarget,
        span: EventSpan,
    ) -> Result<(), BackendError>;
    /// Sets the answer of the user to an invitation.
    async fn respond_to_invitation(
        &self,
        id: &str,
        response: InvitationResponse,
    ) -> Result<(), BackendError>;
    /// Gives a receiver that gets a message after each change of the calendar store.
    fn subscribe_changes(&self) -> broadcast::Receiver<()>;
    /// Gives a receiver that gets each change of the connection state.
    fn subscribe_backend_state(&self) -> broadcast::Receiver<BackendState>;
}
