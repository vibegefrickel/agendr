//! The `CalendarBackend` implementation of `MockBackend`. It applies the `EventKit` rules to
//! the in-memory data.

use super::{MockBackend, seed};
use crate::backend::{BackendError, BackendState, CalendarBackend};
use crate::channel::SendOrDrop as _;
use crate::model::instant;
use crate::model::{
    AlarmMutation, Attendee, AuthorizationStatus, CalendarCapabilities, CalendarDateRange,
    CalendarError, CalendarInfo, CalendarPermissions, CalendarSource, CreateCalendarRequest,
    CreateCalendarResponse, DeleteCalendarRequest, DeleteCalendarResponse, Event, EventDraft,
    EventMutationTarget, EventSpan, EventTimeInput, EventTimeMutation, FetchRequest, InstantRange,
    InvitationResponse, InvitationStatus, RenameCalendarRequest, RenameCalendarResponse,
    SetCalendarColorRequest, SetCalendarColorResponse, TimeZoneProvenance,
};
use async_trait::async_trait;
use jiff::{Timestamp, civil::Time};
use tokio::sync::broadcast;
use uuid::Uuid;

impl MockBackend {
    /// Gives the events of a fetch. A zone can shift the instants of an all-day event, so its
    /// trusted dates meet only `dates`. Timed and legacy all-day events meet the instants.
    fn matching_events(
        &self,
        start: Timestamp,
        end: Timestamp,
        dates: CalendarDateRange,
        calendar_ids: &[String],
    ) -> Vec<Event> {
        self.lock_store()
            .events
            .iter()
            .filter(|event| {
                let intersects = event.all_day_date_range().map_or_else(
                    || event.start < end && event.end > start,
                    |(event_start, event_end)| {
                        event_start < dates.end_date_exclusive && event_end > dates.start_date
                    },
                );
                intersects && (calendar_ids.is_empty() || calendar_ids.contains(&event.calendar_id))
            })
            .cloned()
            .collect()
    }
}

/// Gives the UTC dates that a range of instants touches. A local midnight east of UTC ends
/// inside a UTC date, so the end rounds up, and the last local day keeps its all-day events.
fn utc_dates_touched(start: Timestamp, end: Timestamp) -> CalendarDateRange {
    let end = instant::utc_datetime(end);
    let end_date = end.date();
    CalendarDateRange {
        start_date: instant::utc_datetime(start).date(),
        end_date_exclusive: if end.time() == Time::midnight() {
            end_date
        } else {
            end_date.tomorrow().unwrap_or(end_date)
        },
    }
}

#[async_trait]
impl CalendarBackend for MockBackend {
    async fn authorization_status(&self) -> Result<AuthorizationStatus, BackendError> {
        Ok(AuthorizationStatus::FullAccess)
    }
    async fn request_access(&self) -> Result<AuthorizationStatus, BackendError> {
        Ok(AuthorizationStatus::FullAccess)
    }

    async fn calendars(&self) -> Result<Vec<CalendarInfo>, BackendError> {
        Ok(self.lock_store().calendars.clone())
    }
    async fn calendar_capabilities(&self) -> Result<CalendarCapabilities, BackendError> {
        Ok(CalendarCapabilities {
            can_list_sources: true,
            can_create: true,
            can_update: true,
            can_delete: true,
            can_change_color: true,
        })
    }
    async fn calendar_sources(&self) -> Result<Vec<CalendarSource>, BackendError> {
        Ok(seed::seed_sources())
    }
    async fn create_calendar(
        &self,
        request: CreateCalendarRequest,
    ) -> Result<CreateCalendarResponse, BackendError> {
        if request.title.trim().is_empty() {
            return Err(BackendError::Calendar(CalendarError::InvalidTitle));
        }
        if !is_hex_color(&request.color) {
            return Err(BackendError::Calendar(CalendarError::InvalidColor));
        }
        if request.source_id == "mock-denied" {
            return Err(BackendError::Calendar(CalendarError::PermissionDenied));
        }
        if request.source_id != "mock-work" && request.source_id != "mock-personal" {
            return Err(BackendError::Calendar(CalendarError::SourceNotFound));
        }
        let calendar = CalendarInfo {
            id: "calendar-test-created-1".into(),
            source_id: request.source_id,
            title: request.title,
            account: "Mock".into(),
            provider: "Mock".into(),
            color: request.color,
            is_writable: true,
            permissions: CalendarPermissions {
                can_create_events: true,
                can_modify_events: true,
                can_modify_metadata: true,
                can_delete: true,
            },
            enabled: true,
            is_default: false,
        };
        let mut store = self.lock_store();
        store.calendars.retain(|item| item.id != calendar.id);
        store.calendars.push(calendar.clone());
        drop(store);
        self.changes.send_or_drop(());
        Ok(calendar)
    }
    async fn rename_calendar(
        &self,
        request: RenameCalendarRequest,
    ) -> Result<RenameCalendarResponse, BackendError> {
        if request.title.trim().is_empty() {
            return Err(BackendError::Calendar(CalendarError::InvalidTitle));
        }
        let mut store = self.lock_store();
        let calendar = store
            .calendars
            .iter_mut()
            .find(|calendar| calendar.id == request.calendar_id)
            .ok_or(BackendError::Calendar(CalendarError::NotFound))?;
        if !calendar.permissions.can_modify_metadata {
            return Err(BackendError::Calendar(CalendarError::CannotModifyMetadata));
        }
        request.title.trim().clone_into(&mut calendar.title);
        let renamed = calendar.clone();
        self.changes.send_or_drop(());
        Ok(renamed)
    }
    async fn set_calendar_color(
        &self,
        request: SetCalendarColorRequest,
    ) -> Result<SetCalendarColorResponse, BackendError> {
        if !is_hex_color(&request.color) {
            return Err(BackendError::Calendar(CalendarError::InvalidColor));
        }
        let mut store = self.lock_store();
        let calendar = store
            .calendars
            .iter_mut()
            .find(|calendar| calendar.id == request.calendar_id)
            .ok_or(BackendError::Calendar(CalendarError::NotFound))?;
        if !calendar.permissions.can_modify_metadata {
            return Err(BackendError::Calendar(CalendarError::CannotModifyMetadata));
        }
        calendar.color = request.color;
        let updated = calendar.clone();
        self.changes.send_or_drop(());
        Ok(updated)
    }
    async fn delete_calendar(
        &self,
        request: DeleteCalendarRequest,
    ) -> Result<DeleteCalendarResponse, BackendError> {
        let mut store = self.lock_store();
        let index = store
            .calendars
            .iter()
            .position(|calendar| calendar.id == request.calendar_id)
            .ok_or(BackendError::Calendar(CalendarError::NotFound))?;
        if !store.calendars[index].permissions.can_delete {
            return Err(BackendError::Calendar(CalendarError::CannotDelete));
        }
        let deleted = store.calendars.remove(index);
        self.changes.send_or_drop(());
        Ok(DeleteCalendarResponse {
            calendar_id: deleted.id,
        })
    }

    async fn events(
        &self,
        start: Timestamp,
        end: Timestamp,
        calendar_ids: &[String],
    ) -> Result<Vec<Event>, BackendError> {
        Ok(self.matching_events(start, end, utc_dates_touched(start, end), calendar_ids))
    }

    async fn fetch_events(
        &self,
        request: FetchRequest,
        calendar_ids: &[String],
    ) -> Result<Vec<Event>, BackendError> {
        let InstantRange { start, end } = request.instant_range;
        let dates = request
            .all_day_range
            .unwrap_or_else(|| utc_dates_touched(start, end));
        Ok(self.matching_events(start, end, dates, calendar_ids))
    }

    async fn create_event(&self, event: EventDraft) -> Result<Event, BackendError> {
        if event.title.trim().is_empty() {
            return Err(BackendError::Invalid("title is required".into()));
        }
        if matches!(&event.time, EventTimeInput::LegacyAllDayUnknown { .. }) {
            return Err(BackendError::Invalid(
                "legacy all-day events cannot be created without floating date identity".into(),
            ));
        }
        let mut store = self.lock_store();
        if !store
            .calendars
            .iter()
            .any(|calendar| calendar.id == event.calendar_id && calendar.is_writable)
        {
            return Err(BackendError::Invalid("select a writable calendar".into()));
        }
        let time = event.time.clone();
        let created = draft_to_event(event, Uuid::new_v4().to_string());
        store.last_created_time = Some(time);
        store.events.push(created.clone());
        self.changes.send_or_drop(());
        Ok(created)
    }

    async fn update_event(
        &self,
        event: EventDraft,
        span: EventSpan,
        alarms: AlarmMutation,
        time_mutation: EventTimeMutation,
    ) -> Result<Event, BackendError> {
        let id = event
            .id
            .clone()
            .ok_or_else(|| BackendError::Invalid("event id is required".into()))?;
        let mut store = self.lock_store();
        store.last_update_span = Some(span);
        store.last_updated_time = Some(event.time.clone());
        store.last_update_time_mutation = Some(time_mutation.clone());
        let occurrence_start = event.occurrence_start;
        let slot = store
            .events
            .iter_mut()
            .find(|stored| {
                stored.provider_id.as_deref() == Some(id.as_str())
                    && occurrence_start.is_none_or(|start| stored.start == start)
            })
            .ok_or_else(|| BackendError::NotFound(id.clone()))?;
        let mut updated = draft_to_event(event, slot.id.clone());
        match time_mutation {
            EventTimeMutation::Preserve => {
                updated.start = slot.start;
                updated.end = slot.end;
                updated.all_day = slot.all_day;
                updated.time_zone.clone_from(&slot.time_zone);
                updated.time_zone_provenance = slot.time_zone_provenance;
                updated.all_day_start_date = slot.all_day_start_date;
                updated.all_day_end_date_exclusive = slot.all_day_end_date_exclusive;
            }
            EventTimeMutation::ReplaceAllDay {
                start_date,
                end_date_exclusive,
            } => {
                updated.all_day = true;
                updated.all_day_start_date = Some(start_date);
                updated.all_day_end_date_exclusive = Some(end_date_exclusive);
            }
            EventTimeMutation::ReplaceLegacy => {}
        }
        if matches!(alarms, AlarmMutation::Preserve) {
            updated.alarms.clone_from(&slot.alarms);
        }
        *slot = updated.clone();
        self.changes.send_or_drop(());
        Ok(updated)
    }

    async fn delete_event(
        &self,
        target: EventMutationTarget,
        span: EventSpan,
    ) -> Result<(), BackendError> {
        let mut store = self.lock_store();
        store.last_delete_span = Some(span);
        let before = store.events.len();
        store.events.retain(|event| {
            event.provider_id.as_deref() != Some(target.provider_id.as_str())
                || event.calendar_id != target.calendar_id
                || event.start != target.occurrence_start
        });
        if before == store.events.len() {
            return Err(BackendError::NotFound(target.provider_id));
        }
        self.changes.send_or_drop(());
        Ok(())
    }

    async fn respond_to_invitation(
        &self,
        id: &str,
        response: InvitationResponse,
    ) -> Result<(), BackendError> {
        let mut store = self.lock_store();
        let event = store
            .events
            .iter_mut()
            .find(|event| event.id == id)
            .ok_or_else(|| BackendError::NotFound(id.into()))?;
        event.invitation_status = match response {
            InvitationResponse::Accept => InvitationStatus::Accepted,
            InvitationResponse::Decline => InvitationStatus::Declined,
            InvitationResponse::Maybe => InvitationStatus::Tentative,
        };
        self.changes.send_or_drop(());
        Ok(())
    }

    fn subscribe_changes(&self) -> broadcast::Receiver<()> {
        self.changes.subscribe()
    }
    fn subscribe_backend_state(&self) -> broadcast::Receiver<BackendState> {
        self.states.subscribe()
    }
}

/// Accepts a `#RRGGBB` color with the rule of the config file.
pub(super) fn is_hex_color(color: &str) -> bool {
    crate::model::parse_hex_color(color).is_some()
}

/// Builds the stored event of a draft. New attendees start as pending required persons.
fn draft_to_event(draft: EventDraft, id: String) -> Event {
    let provider_id = draft.id.clone().unwrap_or_else(|| id.clone());
    let (start, end, all_day, all_day_start_date, all_day_end_date_exclusive) = match draft.time {
        EventTimeInput::Timed { start, end } => (start, end, false, None, None),
        EventTimeInput::AllDay {
            start_date,
            end_date_exclusive,
        } => {
            // The instants serve the range queries. The floating dates stay the authority.
            let start = instant::from_utc(start_date.to_datetime(Time::midnight()));
            let end = instant::from_utc(end_date_exclusive.to_datetime(Time::midnight()));
            (start, end, true, Some(start_date), Some(end_date_exclusive))
        }
        EventTimeInput::LegacyAllDayUnknown { start, end } => (start, end, true, None, None),
    };
    Event {
        id,
        provider_id: Some(provider_id),
        series_id: None,
        calendar_id: draft.calendar_id,
        title: draft.title,
        start,
        end,
        all_day,
        all_day_start_date,
        all_day_end_date_exclusive,
        location: draft.location,
        notes: draft.notes,
        url: draft.url,
        time_zone: draft.time_zone,
        time_zone_provenance: TimeZoneProvenance::ExplicitEvent,
        availability: draft.availability,
        organizer: None,
        attendees: draft
            .attendees
            .into_iter()
            .map(|email| Attendee {
                name: String::new(),
                email,
                status: InvitationStatus::Pending,
                is_current_user: false,
                role: "required".into(),
                participant_type: "person".into(),
                schedule_status: "pending".into(),
            })
            .collect(),
        alarms: draft.alarms,
        has_recurrence: !draft.recurrence.is_empty(),
        recurrence: draft.recurrence,
        is_detached: false,
        invitation_status: InvitationStatus::Unknown,
    }
}
