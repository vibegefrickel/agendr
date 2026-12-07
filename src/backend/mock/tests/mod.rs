mod all_day_fetch;
mod calendars;
mod events;
mod invitations;

use super::MockBackend;
use super::seed::fixture_start;
use crate::backend::{BackendError, CalendarBackend};
use crate::model::{
    AlarmMutation, AuthorizationStatus, CalendarDateRange, CalendarError, CreateCalendarRequest,
    DeleteCalendarRequest, EventDraft, EventMutationTarget, EventSpan, EventTimeInput,
    EventTimeMutation, FetchRequest, InstantRange, InvitationStatus, RecurrenceFrequency,
    RecurrenceRule, RenameCalendarRequest, SetCalendarColorRequest,
};
