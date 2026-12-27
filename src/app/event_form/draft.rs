//! The conversion of the form text into an event draft and a time mutation.

use super::{BlankTitle, EditorMode, EventForm, OpenedTime};
use crate::model::{instant, local_time};
use crate::{
    app::{Clock, recurrence_editor::RecurrenceEditorState},
    model::{
        AlarmMutation, CalendarInfo, EventDraft, EventSpan, EventTimeInput, EventTimeMutation,
        RecurrenceFrequency, RecurrenceRule,
    },
};
use jiff::{
    Timestamp, ToSpan as _,
    civil::{Date, DateTime, Time},
    tz::TimeZone,
};
use tuilibr::text_field::TextField;

/// The text format of a timed start or end.
pub(super) const TIMED_FORMAT: &str = "%Y-%m-%d %H:%M";

/// The text format of an all-day start or end.
pub(super) const DATE_FORMAT: &str = "%Y-%m-%d";

impl EventForm {
    /// Makes sure that the form is valid and gives the draft, the span and the alarm change of
    /// the save.
    pub fn to_draft(
        &self,
        calendars: &[CalendarInfo],
        clock: &Clock,
    ) -> Result<(EventDraft, EventSpan, AlarmMutation), String> {
        if matches!(self.editor_mode, EditorMode::Edit { .. }) && self.id.is_none() {
            return Err("Event provider identity is unavailable; refresh before editing".into());
        }
        if self.title.text().trim().is_empty() && self.blank_title == BlankTitle::Required {
            return Err("Title is required".into());
        }
        let calendar = calendars
            .get(self.calendar_index)
            .ok_or("Select a calendar")?;
        if !calendar.is_writable {
            return Err("Selected calendar is read-only".into());
        }
        let (time, recurrence_start) = self.draft_time(clock)?;
        let opened = self.opened_text.as_ref();
        let url = self.url.text().trim();
        // An unchanged URL goes out as it came, so that a `mailto:` or `tel:` link stays savable.
        let url_changed = opened.is_none_or(|opened| opened.url.trim() != url);
        if url_changed && !url.is_empty() && !url.contains("://") {
            return Err("URL must include a scheme, such as https://".into());
        }
        // A space in the host fails in the helper. The form refuses every space, which is stricter.
        if url_changed && url.contains(char::is_whitespace) {
            return Err("URL must not contain spaces".into());
        }
        self.check_time_zone()?;
        let updating = self.id.is_some();
        let (alarms, alarm_mutation) = self.alarm_state.draft_alarms_and_mutation(updating)?;
        Ok((
            EventDraft {
                id: self.id.clone(),
                occurrence_id: self.occurrence_id.clone(),
                occurrence_start: self.occurrence_start,
                occurrence_calendar_id: self.occurrence_calendar_id.clone(),
                calendar_id: calendar.id.clone(),
                title: save_text(&self.title, opened.map(|opened| opened.title.as_str())),
                time,
                location: save_text(
                    &self.location,
                    opened.map(|opened| opened.location.as_str()),
                ),
                notes: save_text(&self.notes, opened.map(|opened| opened.notes.as_str())),
                url: url.into(),
                time_zone: self.draft_time_zone(),
                availability: self.availability,
                // EventKit gives attendees as read-only. The helper keeps them on the event.
                attendees: vec![],
                alarms,
                recurrence: self
                    .rules_for_save(recurrence_start, &event_zone(self.time_zone.text(), clock))?,
            },
            self.span,
            alarm_mutation,
        ))
    }

    /// Gives the time of the draft and the date that anchors its recurrence rule.
    fn draft_time(&self, clock: &Clock) -> Result<(EventTimeInput, Date), String> {
        let duplicate = matches!(self.editor_mode, EditorMode::Duplicate { .. });
        if duplicate && self.all_day && self.all_day_editor.is_none() && !self.all_day_switched {
            // A legacy all-day event shows timed text, so its form has no dates to copy.
            return Err("Cannot safely duplicate legacy all-day event until refreshed".into());
        }
        if (duplicate || matches!(self.editor_mode, EditorMode::Create)) && self.all_day {
            let (start_date, end_date_exclusive) = self.all_day_text_dates()?;
            return Ok((
                EventTimeInput::all_day(start_date, end_date_exclusive)?,
                start_date,
            ));
        }
        let (start, end) = self.draft_instants(clock)?;
        if let Some(opened) = self.unchanged_zero_length_time() {
            // `Preserve` also skips the zone, so a zone change cannot go out with it.
            if opened.time_zone_text.trim() != self.time_zone.text().trim() {
                return Err(
                    "Set an end after the start before you change the time zone of a zero-length event"
                        .into(),
                );
            }
            // `Preserve` leaves the time untouched, so the helper never reads this range.
            return Ok((
                EventTimeInput::Timed { start, end },
                self.recurrence_anchor(start, clock)?,
            ));
        }
        if end <= start {
            return Err("End must be after start".into());
        }
        let time = if self.all_day {
            EventTimeInput::legacy_all_day_unknown(start, end)?
        } else {
            EventTimeInput::timed(start, end)?
        };
        Ok((time, self.recurrence_anchor(start, clock)?))
    }

    /// Gives the start date that the repeat end must not precede.
    ///
    /// The instants of an all-day update are the original dates at UTC midnight, so they do not
    /// show moved dates, and west of UTC they read as the day before.
    fn recurrence_anchor(&self, start: Timestamp, clock: &Clock) -> Result<Date, String> {
        if self.all_day && (self.all_day_editor.is_some() || self.all_day_switched) {
            return Ok(self.all_day_text_dates()?.0);
        }
        Ok(start
            .to_zoned_datetime(event_zone(self.time_zone.text(), clock))
            .date())
    }

    /// Gives the opened time of a zero-length timed event whose time text the user did not
    /// change. `EventKit` gives such events, but a typed timed range needs an end after its start.
    fn unchanged_zero_length_time(&self) -> Option<&OpenedTime> {
        self.opened_time.as_ref().filter(|opened| {
            !self.all_day
                && self.id.is_some()
                && opened.end <= opened.start
                && opened.start_for(self.start.text()).is_some()
                && opened.end_for(self.end.text()).is_some()
        })
    }

    /// Gives the start and end instants of an update or a timed create.
    fn draft_instants(&self, clock: &Clock) -> Result<(Timestamp, Timestamp), String> {
        if self.all_day
            && let Some(state) = &self.all_day_editor
        {
            return Ok((
                utc_midnight(state.original_start),
                utc_midnight(state.original_end_exclusive),
            ));
        }
        if self.all_day && self.all_day_switched {
            // `ReplaceAllDay` carries the dates of a timed event that became all-day. The
            // update payload also needs instants, so they come from the same dates.
            let (start_date, end_date_exclusive) = self.all_day_text_dates()?;
            return Ok((utc_midnight(start_date), utc_midnight(end_date_exclusive)));
        }
        let zone = clock.zone();
        let opened = self.opened_time.as_ref();
        let start = match opened.and_then(|opened| opened.start_for(self.start.text())) {
            Some(start) => start,
            None => parse_local(self.start.text(), &zone)?,
        };
        let end = match opened.and_then(|opened| opened.end_for(self.end.text())) {
            Some(end) => end,
            None => parse_local(self.end.text(), &zone)?,
        };
        Ok((start, end))
    }

    /// Refuses a changed zone name that jiff does not know, because the helper skips it silently.
    fn check_time_zone(&self) -> Result<(), String> {
        let zone = self.time_zone.text().trim();
        let opened = self
            .opened_time
            .as_ref()
            .map(|opened| opened.time_zone_text.trim());
        if zone.is_empty() || opened == Some(zone) || TimeZone::get(zone).is_ok() {
            return Ok(());
        }
        Err(format!("Unknown time zone “{zone}”"))
    }

    /// Sends no zone for a floating event whose zone field the user did not change.
    fn draft_time_zone(&self) -> String {
        let zone = self.time_zone.text().trim();
        if self.fallback_time_zone.as_deref().map(str::trim) == Some(zone) {
            String::new()
        } else {
            zone.into()
        }
    }

    /// Reads the date text of an all-day form as a start date and an exclusive end date.
    fn all_day_text_dates(&self) -> Result<(Date, Date), String> {
        let start = Date::strptime(DATE_FORMAT, self.start.text().trim())
            .ok()
            .ok_or("All-day start date must use YYYY-MM-DD")?;
        let inclusive_end = Date::strptime(DATE_FORMAT, self.end.text().trim())
            .ok()
            .ok_or("All-day end date must use YYYY-MM-DD")?;
        if inclusive_end < start {
            return Err("All-day end date must not be before start date".into());
        }
        let end_exclusive = inclusive_end
            .checked_add(1.day())
            .ok()
            .ok_or("All-day end date is out of range")?;
        Ok((start, end_exclusive))
    }

    /// Tells the helper how an update writes the time. Unchanged trusted dates stay untouched.
    pub(super) fn time_mutation(&self) -> Result<EventTimeMutation, String> {
        if self.all_day
            && let Some(state) = &self.all_day_editor
        {
            let (start, end_exclusive) = self.all_day_text_dates()?;
            return Ok(
                if (start, end_exclusive) == (state.original_start, state.original_end_exclusive) {
                    EventTimeMutation::Preserve
                } else {
                    EventTimeMutation::ReplaceAllDay {
                        start_date: start,
                        end_date_exclusive: end_exclusive,
                    }
                },
            );
        }
        if self.id.is_some() && self.all_day && self.all_day_switched {
            // `Preserve` keeps `isAllDay` of a timed event that became all-day, so the dates go.
            let (start_date, end_date_exclusive) = self.all_day_text_dates()?;
            return Ok(EventTimeMutation::ReplaceAllDay {
                start_date,
                end_date_exclusive,
            });
        }
        // A legacy all-day event without trusted dates and an unchanged zero-length event keep
        // their time. Every other update sends its timed range, which also ends the all-day
        // state of a switched event.
        Ok(
            if (self.id.is_some() && self.all_day) || self.unchanged_zero_length_time().is_some() {
                EventTimeMutation::Preserve
            } else {
                EventTimeMutation::ReplaceLegacy
            },
        )
    }

    /// Gives the rules of the save. A weekly rule takes the days of the weekday row.
    fn rules_for_save(
        &self,
        event_start: Date,
        zone: &TimeZone,
    ) -> Result<Vec<RecurrenceRule>, String> {
        let mut state = self.recurrence.clone();
        if let RecurrenceEditorState::Structured(data) = &mut state
            && data.rule.frequency == RecurrenceFrequency::Weekly
        {
            data.rule.days_of_week = self
                .weekday_selection
                .iter()
                .map(|day| day.code().into())
                .collect();
        }
        state
            .to_rules(event_start, zone)
            .map_err(|error| error.to_string())
    }
}

/// Keeps an unchanged field of an opened event byte-equal to the provider text. An edited
/// field and a field of a new event go out trimmed.
fn save_text(field: &TextField, opened: Option<&str>) -> String {
    let text = field.text();
    if opened == Some(text) {
        text.into()
    } else {
        text.trim().into()
    }
}

/// Gives midnight UTC on `date`, the instant form of an all-day date in the update payload.
fn utc_midnight(date: Date) -> Timestamp {
    instant::from_utc(date.to_datetime(Time::midnight()))
}

/// Gives the form text of an instant in `zone`.
pub(in crate::app) fn timed_text(instant: Timestamp, zone: &TimeZone) -> String {
    instant
        .to_zoned_datetime(zone.clone())
        .strftime(TIMED_FORMAT)
        .to_string()
}

/// Gives the zone of an event, or the zone of the app clock for an event without a valid zone.
pub(super) fn event_zone(time_zone: &str, clock: &Clock) -> TimeZone {
    TimeZone::get(time_zone.trim()).unwrap_or_else(|_| clock.zone())
}

/// Parses a date and time text in the zone of the app clock.
pub(super) fn parse_local(text: &str, zone: &TimeZone) -> Result<Timestamp, String> {
    let local = DateTime::strptime(TIMED_FORMAT, text.trim())
        .ok()
        .ok_or_else(|| "Date/time must use YYYY-MM-DD HH:MM".to_owned())?;
    local_time::resolve(zone, local)
        .single()
        .map(|date_time| date_time.timestamp())
        .ok_or_else(|| "Date/time is ambiguous or invalid in the local time zone".into())
}

/// Reads the calendar date of a timed text or an all-day text. The result is a date for the
/// display only and never becomes an instant of an all-day event.
pub(super) fn form_calendar_date(text: &str) -> Option<Date> {
    Date::strptime(DATE_FORMAT, text.trim()).ok().or_else(|| {
        DateTime::strptime(TIMED_FORMAT, text.trim())
            .ok()
            .map(DateTime::date)
    })
}
