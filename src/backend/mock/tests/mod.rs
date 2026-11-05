mod all_day_fetch;
mod calendars;
mod events;
mod invitations;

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
