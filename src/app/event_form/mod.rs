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
    layout::time_of_minute,
    model::{
        Attendee, Availability, CalendarInfo, Event, EventDraft, EventSpan, RecurrenceFrequency,
        RecurrenceMutationScope, RecurrenceRule, TimeZoneProvenance, local_time,
    },
};
use draft::{TIMED_FORMAT, event_zone};

/// The notice when the editor or a drop waits for the result of the last event change.
pub(in crate::app) const CHANGE_PENDING: &str = "Wait until the last change is saved";
use jiff::{SignedDuration, Timestamp, ToSpan as _, civil::Date, tz::TimeZone};
use std::collections::BTreeSet;
use tuilibr::text_field::TextField;

/// The origin of the editor. A duplicate has no ID yet, but it is not an ordinary create.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorMode {
    /// The user creates a new event.
    Create,
    /// The user changes an existing event.
    Edit {
        /// The ID of the event that the editor changes.
        event_id: String,
    },
    /// The user makes a new event from a copy of an existing event.
    Duplicate {
        /// The ID of the event that the editor copies.
        source_id: String,
    },
}

/// Tells whether the editor takes changes. The event of a calendar without write permission
/// opens read-only: no key changes a value, and Ctrl-S does nothing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormAccess {
    /// The user can change the values.
    Editable,
    /// The form is a view that scrolls by rows. `scroll` is the first shown row.
    ReadOnly {
        /// The first row that the view shows.
        scroll: u16,
    },
}

/// Tells whether a save accepts a blank title. An untitled event from Calendar.app can stay
/// untitled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlankTitle {
    Required,
    Allowed,
}

/// The state of the event editor. Each text field keeps the text that the user typed.
#[derive(Debug, Clone)]
pub struct EventForm {
    /// The origin of the editor: create, edit or duplicate.
    pub editor_mode: EditorMode,
    /// The event ID of the opened event. It is `None` for a new event.
    pub id: Option<String>,
    pub(super) occurrence_id: Option<String>,
    pub(super) occurrence_start: Option<Timestamp>,
    pub(super) occurrence_calendar_id: Option<String>,
    /// The text of the title row.
    pub title: TextField,
    /// The position of the chosen calendar in the calendar list.
    pub calendar_index: usize,
    /// The text of the start row.
    pub start: TextField,
    /// The text of the end row.
    pub end: TextField,
    /// The event has no clock times.
    pub all_day: bool,
    /// The text of the location row.
    pub location: TextField,
    /// The text of the notes row.
    pub notes: TextField,
    /// The text of the URL row.
    pub url: TextField,
    /// The state of the alarm editor.
    pub alarm_state: AlarmEditorState,
    /// The state of the recurrence editor.
    pub recurrence: RecurrenceEditorState,
    /// The weekday that the cursor marks in the weekday row.
    pub weekday_cursor: WeekdayCursor,
    /// The weekdays that the user selects for a weekly repeat.
    pub weekday_selection: BTreeSet<WeekdayCursor>,
    /// The text of the time zone row.
    pub time_zone: TextField,
    /// The source of the time zone of the opened event.
    pub time_zone_provenance: TimeZoneProvenance,
    /// The state that other people see for the time, busy or free.
    pub availability: Availability,
    /// The occurrences that the save changes in a repeat series.
    pub span: EventSpan,
    /// The answer of the recurring-scope question. The recurrence rule of the form can change,
    /// so the scope does not come from the rule.
    pub recurrence_scope: Option<RecurrenceMutationScope>,
    /// The position of the selected row in `visible_fields`.
    pub selected: usize,
    pub(super) all_day_editor: Option<AllDayEditorState>,
    /// The start and end of the opened event. An unchanged time text keeps these instants on
    /// save, so that a time in a repeated hour needs no new parse.
    pub(super) opened_time: Option<OpenedTime>,
    /// The text fields of the opened event. A new event and a duplicate have none.
    pub(super) opened_text: Option<OpenedText>,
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
    /// Tells whether the keys and Ctrl-S can change the event.
    pub access: FormAccess,
    /// The organizer of the opened event. The editor shows it, and the save never writes it.
    pub organizer: Option<Attendee>,
    /// The attendees of the opened event. The editor shows them, and the save never writes them.
    pub attendees: Vec<Attendee>,
}

/// The trusted dates of an opened all-day event. An unchanged date text keeps them on save.
#[derive(Debug, Clone)]
pub(super) struct AllDayEditorState {
    original_start: Date,
    original_end_exclusive: Date,
}

/// The time text and the instants of an opened event.
#[derive(Debug, Clone)]
pub(super) struct OpenedTime {
    start_text: String,
    end_text: String,
    start: Timestamp,
    end: Timestamp,
    /// The zone text of the opened event. A zero-length event keeps its time only with it.
    time_zone_text: String,
}

/// The title, the location, the notes and the URL of an opened event.
#[derive(Debug, Clone, Default)]
pub(super) struct OpenedText {
    pub(super) title: String,
    pub(super) location: String,
    pub(super) notes: String,
    pub(super) url: String,
}

impl OpenedTime {
    /// Gives the opened start when the start text is unchanged.
    pub(super) fn start_for(&self, text: &str) -> Option<Timestamp> {
        (self.start_text == text).then_some(self.start)
    }

    /// Gives the opened end when the end text is unchanged.
    pub(super) fn end_for(&self, text: &str) -> Option<Timestamp> {
        (self.end_text == text).then_some(self.end)
    }
}

/// Gives the weekday selection of a weekly rule and the cursor on its first day.
fn weekday_state(rules: &[RecurrenceRule]) -> (WeekdayCursor, BTreeSet<WeekdayCursor>) {
    let selection = rules
        .first()
        .filter(|rule| rule.frequency == RecurrenceFrequency::Weekly)
        .map_or_default(|rule| weekday_selection(&rule.days_of_week));
    let cursor = selection
        .iter()
        .next()
        .copied()
        .unwrap_or(WeekdayCursor::Monday);
    (cursor, selection)
}

impl EventForm {
    /// Tells whether the form shows the event without a way to change it.
    pub const fn is_read_only(&self) -> bool {
        matches!(self.access, FormAccess::ReadOnly { .. })
    }

    /// Opens a create form on `date` at `start_minute`, with the default duration.
    pub fn new(
        calendar_index: usize,
        calendars: &[CalendarInfo],
        date: Date,
        start_minute: u16,
        duration_minutes: u16,
        clock: &Clock,
    ) -> Self {
        let zone = clock.zone();
        let draft = EventDraft::new_in(
            &zone,
            clock.zoned_now().timestamp(),
            calendars[calendar_index].id.clone(),
            date,
        );
        let start_local = time_of_minute((start_minute / 60).min(23) * 60 + start_minute % 60)
            .and_then(|time| local_time::resolve(&zone, date.to_datetime(time)).single())
            .or_else(|| {
                draft
                    .time
                    .as_timed_range()
                    .map(|(start, _)| start.to_zoned_datetime(zone.clone()))
            })
            // `EventDraft::new_in` builds a timed draft. The current time only fills the type.
            .unwrap_or_else(|| clock.zoned_now());
        let end_local =
            &start_local + SignedDuration::from_mins(i64::from(duration_minutes.max(1)));
        Self::blank(
            calendar_index,
            start_local.strftime(TIMED_FORMAT).to_string(),
            end_local.strftime(TIMED_FORMAT).to_string(),
            draft.time_zone,
        )
    }

    /// Gives an empty timed create form for `new`.
    fn blank(calendar_index: usize, start: String, end: String, time_zone: String) -> Self {
        Self {
            editor_mode: EditorMode::Create,
            id: None,
            occurrence_id: None,
            occurrence_start: None,
            occurrence_calendar_id: None,
            title: TextField::default(),
            calendar_index,
            start: start.into(),
            end: end.into(),
            all_day: false,
            location: TextField::default(),
            notes: TextField::default(),
            url: TextField::default(),
            alarm_state: AlarmEditorState::new_event(),
            recurrence: RecurrenceEditorState::none(),
            weekday_cursor: WeekdayCursor::Monday,
            weekday_selection: BTreeSet::new(),
            time_zone: time_zone.into(),
            time_zone_provenance: TimeZoneProvenance::ExplicitEvent,
            availability: Availability::Busy,
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            selected: 0,
            all_day_editor: None,
            opened_time: None,
            opened_text: None,
            all_day_timed_backup: None,
            dirty: false,
            all_day_switched: false,
            all_day_alarm_backup: None,
            blank_title: BlankTitle::Required,
            fallback_time_zone: None,
            access: FormAccess::Editable,
            organizer: None,
            attendees: Vec::new(),
        }
    }

    /// Opens an edit form with the values of `event`.
    pub fn from_event(event: &Event, calendars: &[CalendarInfo], clock: &Clock) -> Self {
        let trusted_all_day = event.all_day_date_range();
        let (weekday_cursor, weekday_selection) = weekday_state(&event.recurrence);
        let (start, end) = time_text(event, trusted_all_day, clock);
        Self {
            editor_mode: EditorMode::Edit {
                event_id: event.id.clone(),
            },
            id: event.provider_id.clone(),
            occurrence_id: Some(event.id.clone()),
            occurrence_start: Some(event.start),
            occurrence_calendar_id: Some(event.calendar_id.clone()),
            title: event.title.as_str().into(),
            calendar_index: calendars
                .iter()
                .position(|calendar| calendar.id == event.calendar_id)
                .unwrap_or(0),
            opened_time: Some(OpenedTime {
                start_text: start.clone(),
                end_text: end.clone(),
                start: event.start,
                end: event.end,
                time_zone_text: event.time_zone.clone(),
            }),
            opened_text: Some(OpenedText {
                title: event.title.clone(),
                location: event.location.clone(),
                notes: event.notes.clone(),
                url: event.url.clone(),
            }),
            start: start.into(),
            end: end.into(),
            all_day: event.all_day,
            location: event.location.as_str().into(),
            notes: event.notes.as_str().into(),
            url: event.url.as_str().into(),
            alarm_state: AlarmEditorState::from_event_alarms(
                &event.alarms,
                event.all_day,
                event.time_zone_provenance,
            ),
            recurrence: RecurrenceEditorState::from_rules_in(
                &event.recurrence,
                &event_zone(&event.time_zone, clock),
            ),
            weekday_cursor,
            weekday_selection,
            time_zone: event.time_zone.as_str().into(),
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
            access: FormAccess::Editable,
            organizer: event.organizer.clone(),
            attendees: event.attendees.clone(),
        }
    }

    /// Fills the repeat rows from `rules`, so that a new event from the insert line opens with
    /// its repeat. `zone` reads the end date of a rule.
    pub(in crate::app) fn with_recurrence(
        mut self,
        rules: &[RecurrenceRule],
        zone: &TimeZone,
    ) -> Self {
        self.recurrence = RecurrenceEditorState::from_rules_in(rules, zone);
        (self.weekday_cursor, self.weekday_selection) = weekday_state(rules);
        self
    }

    /// Keeps the instants of a parsed draft. An unchanged time text then needs no new parse,
    /// so that a time in a repeated hour saves like the insert line.
    pub(in crate::app) fn with_opened_time(mut self, start: Timestamp, end: Timestamp) -> Self {
        self.opened_time = Some(OpenedTime {
            start_text: self.start.text().into(),
            end_text: self.end.text().into(),
            start,
            end,
            time_zone_text: self.time_zone.text().into(),
        });
        self
    }

    /// Opens a create form with the values of `event`, without its identity and recurrence.
    pub fn duplicate_from(event: &Event, calendars: &[CalendarInfo], clock: &Clock) -> Self {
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
        // A copy is a new event, so its texts go out trimmed. It keeps the source URL, so that
        // a `mailto:` link of the source stays savable.
        form.opened_text = Some(OpenedText {
            url: event.url.clone(),
            ..OpenedText::default()
        });
        // The copy gets no invitation, so it shows no organizer and no attendees.
        form.organizer = None;
        form.attendees.clear();
        form
    }
}

/// Gives the start and end text of an event. A trusted all-day event shows its dates with an
/// inclusive end. Any other event shows its local times in the zone of the app clock.
fn time_text(
    event: &Event,
    all_day_dates: Option<(Date, Date)>,
    clock: &Clock,
) -> (String, String) {
    let zone = clock.zone();
    let start = all_day_dates.map_or_else(
        || timed_text(event.start, &zone),
        |(start, _)| start.to_string(),
    );
    let end = all_day_dates
        .and_then(|(_, end)| end.checked_sub(1.day()).ok())
        .map_or_else(|| timed_text(event.end, &zone), |end| end.to_string());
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
