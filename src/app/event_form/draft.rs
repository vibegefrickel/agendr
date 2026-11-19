//! The conversion of the form text into an event draft and a time mutation.

use super::{BlankTitle, EditorMode, EventForm};
use crate::{
    app::{Clock, ClockZone, recurrence_editor::RecurrenceEditorState},
    model::{
        AlarmMutation, CalendarInfo, EventDraft, EventSpan, EventTimeInput, EventTimeMutation,
        RecurrenceFrequency, RecurrenceRule,
    },
};
use chrono::{DateTime, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};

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
        clock: Clock,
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
        let url = self.url.text().trim();
        if !url.is_empty() && !url.contains("://") {
            return Err("URL must include a scheme, such as https://".into());
        }
        let updating = self.id.is_some();
        let (alarms, alarm_mutation) = self.alarm_state.draft_alarms_and_mutation(updating)?;
        Ok((
            EventDraft {
                id: self.id.clone(),
                occurrence_id: self.occurrence_id.clone(),
                occurrence_start: self.occurrence_start,
                occurrence_calendar_id: self.occurrence_calendar_id.clone(),
                calendar_id: calendar.id.clone(),
                title: self.title.text().trim().into(),
                time,
                location: self.location.text().trim().into(),
                notes: self.notes.text().trim().into(),
                url: url.into(),
                time_zone: self.draft_time_zone(),
                availability: self.availability,
                // EventKit gives attendees as read-only. The helper keeps them on the event.
                attendees: vec![],
                alarms,
                recurrence: self
                    .rules_for_save(recurrence_start, event_zone(self.time_zone.text(), clock))?,
            },
            self.span,
            alarm_mutation,
        ))
    }

    /// Gives the time of the draft and the date that anchors its recurrence rule.
    fn draft_time(&self, clock: Clock) -> Result<(EventTimeInput, NaiveDate), String> {
        if matches!(self.editor_mode, EditorMode::Duplicate { .. }) && self.all_day {
            let state = self
                .all_day_editor
                .as_ref()
                .ok_or("Cannot safely duplicate legacy all-day event until refreshed")?;
            return Ok((
                EventTimeInput::all_day(state.original_start, state.original_end_exclusive)?,
                state.original_start,
            ));
        }
        if matches!(self.editor_mode, EditorMode::Create) && self.all_day {
            let (start_date, end_date_exclusive) = self.all_day_text_dates()?;
            return Ok((
                EventTimeInput::all_day(start_date, end_date_exclusive)?,
                start_date,
            ));
        }
        let (start, end) = self.draft_instants(clock)?;
        if end <= start {
            return Err("End must be after start".into());
        }
        let time = if self.all_day {
            EventTimeInput::legacy_all_day_unknown(start, end)?
        } else {
            EventTimeInput::timed(start, end)?
        };
        Ok((time, start.with_timezone(&clock.zone()).date_naive()))
    }

    /// Gives the start and end instants of an update or a timed create.
    fn draft_instants(&self, clock: Clock) -> Result<(DateTime<Utc>, DateTime<Utc>), String> {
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
        Ok((
            parse_local(self.start.text(), zone)?,
            parse_local(self.end.text(), zone)?,
        ))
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
    fn all_day_text_dates(&self) -> Result<(NaiveDate, NaiveDate), String> {
        let start = NaiveDate::parse_from_str(self.start.text().trim(), DATE_FORMAT)
            .ok()
            .ok_or("All-day start date must use YYYY-MM-DD")?;
        let inclusive_end = NaiveDate::parse_from_str(self.end.text().trim(), DATE_FORMAT)
            .ok()
            .ok_or("All-day end date must use YYYY-MM-DD")?;
        if inclusive_end < start {
            return Err("All-day end date must not be before start date".into());
        }
        let end_exclusive = inclusive_end
            .checked_add_signed(Duration::days(1))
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
        // A legacy all-day event without trusted dates keeps its time. Every other update
        // sends its timed range, which also ends the all-day state of a switched event.
        Ok(if self.id.is_some() && self.all_day {
            EventTimeMutation::Preserve
        } else {
            EventTimeMutation::ReplaceLegacy
        })
    }

    /// Gives the rules of the save. A weekly rule takes the days of the weekday row.
    fn rules_for_save(
        &self,
        event_start: NaiveDate,
        zone: ClockZone,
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

/// Gives midnight UTC on `date`, the instant form of an all-day date in the update payload.
fn utc_midnight(date: NaiveDate) -> DateTime<Utc> {
    date.and_time(NaiveTime::MIN).and_utc()
}

/// Gives the form text of an instant in `zone`.
pub(in crate::app) fn timed_text(instant: DateTime<Utc>, zone: ClockZone) -> String {
    instant
        .with_timezone(&zone)
        .format(TIMED_FORMAT)
        .to_string()
}

/// Gives the zone of an event, or the zone of the app clock for an event without a valid zone.
pub(super) fn event_zone(time_zone: &str, clock: Clock) -> ClockZone {
    time_zone
        .trim()
        .parse::<chrono_tz::Tz>()
        .map_or_else(|_| clock.zone(), ClockZone::Named)
}

/// Parses a date and time text in the zone of the app clock.
pub(super) fn parse_local(text: &str, zone: ClockZone) -> Result<DateTime<Utc>, String> {
    let naive = NaiveDateTime::parse_from_str(text.trim(), TIMED_FORMAT)
        .ok()
        .ok_or_else(|| "Date/time must use YYYY-MM-DD HH:MM".to_owned())?;
    zone.from_local_datetime(&naive)
        .single()
        .map(|date_time| date_time.with_timezone(&Utc))
        .ok_or_else(|| "Date/time is ambiguous or invalid in the local time zone".into())
}

/// Reads the calendar date of a timed text or an all-day text. The result is a date for the
/// display only and never becomes an instant of an all-day event.
pub(super) fn form_calendar_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.trim(), DATE_FORMAT)
        .ok()
        .or_else(|| {
            NaiveDateTime::parse_from_str(text.trim(), TIMED_FORMAT)
                .ok()
                .map(|date_time| date_time.date())
        })
}
