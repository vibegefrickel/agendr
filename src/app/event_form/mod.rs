//! The event editor: its state, its fields, the conversion to a draft and the delete and
//! recurring-scope confirmations.

mod confirmations;
mod draft;
mod editing;
mod fields;
mod handlers;

pub use confirmations::{DeleteFlow, RecurrenceMutationAction, RecurringMutation};
pub(in crate::app) use draft::timed_text;
pub use fields::FormField;

use crate::{
    app::{
        Clock,
        alarm_editor::AlarmEditorState,
        recurrence_editor::{RecurrenceEditorState, WeekdayCursor},
    },
    model::{
        Availability, CalendarInfo, Event, EventDraft, EventSpan, RecurrenceFrequency,
        RecurrenceMutationScope, TimeZoneProvenance,
    },
    quick_add::QuickAddDraft,
};
use chrono::{DateTime, Duration, NaiveDate, Utc};
use draft::{TIMED_FORMAT, event_zone};
use std::collections::BTreeSet;

/// The origin of the editor. A duplicate has no ID yet, but it is not an ordinary create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorMode {
    Create,
    Edit { event_id: String },
    Duplicate { source_id: String },
}

/// Tells if a save accepts a blank title. An untitled event from Calendar.app can stay untitled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlankTitle {
    Required,
    Allowed,
}

/// The state of the event editor. Each text field keeps the text that the user typed.
#[derive(Debug, Clone)]
pub struct EventForm {
    pub editor_mode: EditorMode,
    pub id: Option<String>,
    pub(super) occurrence_id: Option<String>,
    pub(super) occurrence_start: Option<DateTime<Utc>>,
    pub(super) occurrence_calendar_id: Option<String>,
    pub title: String,
    pub calendar_index: usize,
    pub start: String,
    pub end: String,
    pub all_day: bool,
    pub location: String,
    pub notes: String,
    pub url: String,
    pub alarm_state: AlarmEditorState,
    pub recurrence: RecurrenceEditorState,
    pub weekday_cursor: WeekdayCursor,
    pub weekday_selection: BTreeSet<WeekdayCursor>,
    pub time_zone: String,
    pub time_zone_provenance: TimeZoneProvenance,
    pub availability: Availability,
    pub span: EventSpan,
    /// The answer of the recurring-scope question. The recurrence rule of the form can change,
    /// so the scope does not come from the rule.
    pub recurrence_scope: Option<RecurrenceMutationScope>,
    pub selected: usize,
    pub(super) all_day_editor: Option<AllDayEditorState>,
    /// The timed text from before a switch to all-day. A switch back restores the exact text,
    /// and the all-day save never reads these instants as dates.
    pub(super) all_day_timed_backup: Option<(String, String)>,
    /// The user changed a value since the form opened. Esc then asks before it discards.
    pub dirty: bool,
    /// The all-day value differs from the opened event. The save then replaces the time.
    pub(super) all_day_switched: bool,
    /// The alarm state that the last switch to all-day replaced. A switch back restores it.
    pub(super) all_day_alarm_backup: Option<AlarmEditorState>,
    /// An edit of an untitled event can keep it untitled.
    pub(super) blank_title: BlankTitle,
    /// The zone that the helper reported for a floating event. If the zone field still holds
    /// it, the save sends no zone, so the event stays floating.
    pub(super) fallback_time_zone: Option<String>,
}

/// The trusted dates of an opened all-day event. An unchanged date text keeps them on save.
#[derive(Debug, Clone)]
pub(super) struct AllDayEditorState {
    original_start: NaiveDate,
    original_end_exclusive: NaiveDate,
}

impl EventForm {
    /// Opens a create form on `date` at `start_minute`, with the default duration.
    pub fn new(
        calendar_index: usize,
        calendars: &[CalendarInfo],
        date: NaiveDate,
        start_minute: u16,
        duration_minutes: u16,
        clock: Clock,
    ) -> Self {
        let zone = clock.zone();
        let draft = EventDraft::new_in(
            &zone,
            clock.zoned_now().with_timezone(&Utc),
            calendars[calendar_index].id.clone(),
            date,
        );
        let start_local = date
            .and_hms_opt(
                u32::from((start_minute / 60).min(23)),
                (start_minute % 60).into(),
                0,
            )
            .and_then(|value| value.and_local_timezone(zone).single())
            .or_else(|| {
                draft
                    .time
                    .as_timed_range()
                    .map(|(start, _)| start.with_timezone(&zone))
            })
            // `EventDraft::new_in` builds a timed draft. The current time only fills the type.
            .unwrap_or_else(|| clock.zoned_now());
        let end_local = start_local + Duration::minutes(i64::from(duration_minutes.max(1)));
        Self::blank(
            calendar_index,
            start_local.format(TIMED_FORMAT).to_string(),
            end_local.format(TIMED_FORMAT).to_string(),
            draft.time_zone,
        )
    }

    /// Opens the details of a Quick Add draft. The form counts as changed, so Esc asks first.
    pub(in crate::app) fn from_quick_add(
        draft: QuickAddDraft,
        calendar_index: usize,
        start: String,
        end: String,
        all_day: bool,
        time_zone: String,
    ) -> Self {
        Self {
            title: draft.title,
            all_day,
            location: draft.location,
            notes: draft.notes,
            alarm_state: AlarmEditorState::from_existing(&draft.alarms),
            recurrence: RecurrenceEditorState::from_rules(&draft.recurrence),
            dirty: true,
            ..Self::blank(calendar_index, start, end, time_zone)
        }
    }

    /// Gives an empty timed create form, the common base of `new` and `from_quick_add`.
    fn blank(calendar_index: usize, start: String, end: String, time_zone: String) -> Self {
        Self {
            editor_mode: EditorMode::Create,
            id: None,
            occurrence_id: None,
            occurrence_start: None,
            occurrence_calendar_id: None,
            title: String::new(),
            calendar_index,
            start,
            end,
            all_day: false,
            location: String::new(),
            notes: String::new(),
            url: String::new(),
            alarm_state: AlarmEditorState::new_event(),
            recurrence: RecurrenceEditorState::none(),
            weekday_cursor: WeekdayCursor::Monday,
            weekday_selection: BTreeSet::new(),
            time_zone,
            time_zone_provenance: TimeZoneProvenance::ExplicitEvent,
            availability: Availability::Busy,
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            selected: 0,
            all_day_editor: None,
            all_day_timed_backup: None,
            dirty: false,
            all_day_switched: false,
            all_day_alarm_backup: None,
            blank_title: BlankTitle::Required,
            fallback_time_zone: None,
        }
    }

    /// Opens an edit form with the values of `event`.
    pub fn from_event(event: &Event, calendars: &[CalendarInfo], clock: Clock) -> Self {
        let trusted_all_day = event.all_day_date_range();
        let weekday_selection = event
            .recurrence
            .first()
            .filter(|rule| rule.frequency == RecurrenceFrequency::Weekly)
            .map(|rule| weekday_selection(&rule.days_of_week))
            .unwrap_or_default();
        let weekday_cursor = weekday_selection
            .iter()
            .next()
            .copied()
            .unwrap_or(WeekdayCursor::Monday);
        let (start, end) = time_text(event, trusted_all_day, clock);
        Self {
            editor_mode: EditorMode::Edit {
                event_id: event.id.clone(),
            },
            id: event.provider_id.clone(),
            occurrence_id: Some(event.id.clone()),
            occurrence_start: Some(event.start),
            occurrence_calendar_id: Some(event.calendar_id.clone()),
            title: event.title.clone(),
            calendar_index: calendars
                .iter()
                .position(|calendar| calendar.id == event.calendar_id)
                .unwrap_or(0),
            start,
            end,
            all_day: event.all_day,
            location: event.location.clone(),
            notes: event.notes.clone(),
            url: event.url.clone(),
            alarm_state: AlarmEditorState::from_event_alarms(
                &event.alarms,
                event.all_day,
                event.time_zone_provenance,
            ),
            recurrence: RecurrenceEditorState::from_rules_in(
                &event.recurrence,
                event_zone(&event.time_zone, clock),
            ),
            weekday_cursor,
            weekday_selection,
            time_zone: event.time_zone.clone(),
            time_zone_provenance: event.time_zone_provenance,
            availability: event.availability,
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            selected: 0,
            all_day_editor: trusted_all_day.map(|(original_start, original_end_exclusive)| {
                AllDayEditorState {
                    original_start,
                    original_end_exclusive,
                }
            }),
            all_day_timed_backup: None,
            dirty: false,
            all_day_switched: false,
            all_day_alarm_backup: None,
            blank_title: if event.title.trim().is_empty() {
                BlankTitle::Allowed
            } else {
                BlankTitle::Required
            },
            fallback_time_zone: (event.time_zone_provenance == TimeZoneProvenance::HelperFallback)
                .then(|| event.time_zone.clone()),
        }
    }

    /// Opens a create form with the values of `event`, without its identity and recurrence.
    pub fn duplicate_from(event: &Event, calendars: &[CalendarInfo], clock: Clock) -> Self {
        let mut form = Self::from_event(event, calendars, clock);
        form.editor_mode = EditorMode::Duplicate {
            source_id: event.id.clone(),
        };
        form.id = None;
        form.occurrence_id = None;
        form.occurrence_start = None;
        form.occurrence_calendar_id = None;
        form.recurrence = RecurrenceEditorState::none();
        form.weekday_selection.clear();
        form.span = EventSpan::ThisEvent;
        form.blank_title = BlankTitle::Required;
        form.fallback_time_zone = None;
        form
    }
}

/// Gives the start and end text of an event. A trusted all-day event shows its dates with an
/// inclusive end. Any other event shows its local times in the zone of the app clock.
fn time_text(
    event: &Event,
    all_day_dates: Option<(NaiveDate, NaiveDate)>,
    clock: Clock,
) -> (String, String) {
    let zone = clock.zone();
    let start = all_day_dates.map_or_else(
        || timed_text(event.start, zone),
        |(start, _)| start.to_string(),
    );
    let end = all_day_dates
        .and_then(|(_, end)| end.checked_sub_signed(Duration::days(1)))
        .map_or_else(|| timed_text(event.end, zone), |end| end.to_string());
    (start, end)
}

/// Reads the weekday codes of a weekly rule into the selection of the weekday field.
fn weekday_selection(days_of_week: &[String]) -> BTreeSet<WeekdayCursor> {
    days_of_week
        .iter()
        .filter_map(|day| WeekdayCursor::from_code(day))
        .collect()
}

#[cfg(test)]
mod tests;
