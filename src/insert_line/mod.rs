//! The insert line parser.
//!
//! One line of text describes a new event on the active date. The line never parses a date. The
//! caller gives all context, so the result never depends on the machine clock or `EventKit`.
//!
//! German and English phrases start the parts, anywhere in the line:
//!
//! - a time: `um 12`, `12 Uhr`, `from 12 to 14`, `12-14`
//! - a location: `im`, `in`, `bei`, `at`, `@`
//! - the notes: `( … )`, `/`
//! - a calendar: `im Kalender`, `in Kalender`, `in calendar`
//! - a number of days: `3 Tage`, `for 3 days`
//! - a repeat: `täglich`, `jeden Mo und Do`, `every 2 weeks 5x`
//!
//! The other words are the title. The first phrase of a part starts it, and the part runs to
//! the next phrase, marker or parenthesis. The `/` notes run to the end of the line.

mod calendar;
mod days;
mod lexer;
mod phrases;
mod repeat;
mod result;
mod time;

use crate::{
    config::EventConfig,
    layout::MINUTES_PER_DAY,
    model::{CalendarInfo, EventTimeInput},
};
use calendar::calendar_id;
use jiff::{civil::Date, tz::TimeZone};
use lexer::{Parts, part_text, split};
pub use result::{InsertLineDraft, InsertLineParseResult, InsertLineStatus};
use result::{Problem, result};
use time::event_time;

/// The app state that the parser reads.
#[derive(Debug, Clone, Copy)]
pub struct InsertLineContext<'a> {
    /// The active date. The new event starts on this date. A repeat on listed weekdays starts on
    /// the first listed day on or after it.
    pub date: Date,
    /// The zone of the app clock. Times parse in this zone.
    pub zone: &'a TimeZone,
    /// The defaults for the length and the start time of the new event.
    pub event: &'a EventConfig,
    /// The calendars that a name in the line can select.
    pub calendars: &'a [CalendarInfo],
    /// The calendar of a line without a name. `None` picks the first calendar that takes events.
    pub default_calendar_id: Option<&'a str>,
}

/// Parses an insert line into a draft on the date of the context.
pub fn parse(input: &str, context: InsertLineContext<'_>) -> InsertLineParseResult {
    let mut parts = split(input);
    let mut problems = vec![];
    let days = days_of(&mut parts);
    let date = parts
        .repeat
        .as_ref()
        .map_or(context.date, |repeat| repeat.first_date(context.date));
    let recurrence = parts
        .repeat
        .iter()
        .map(|repeat| repeat.rule(date))
        .collect();
    if let Some(repeat) = &parts.repeat
        && days > repeat.longest_event_days()
    {
        problems.push(Problem::Invalid(format!(
            "An event of {days} days cannot repeat {}",
            repeat.name()
        )));
    }
    let context = InsertLineContext { date, ..context };
    let time = event_time(parts.time, days, context).map_err(Problem::Invalid);
    // A long default duration can make a timed event longer than its repeat, and `EventKit`
    // refuses that on save.
    if let (Some(repeat), Ok(EventTimeInput::Timed { start, end })) = (&parts.repeat, &time)
        && end.duration_since(*start).as_mins()
            > i64::from(repeat.longest_event_days()) * i64::from(MINUTES_PER_DAY)
    {
        problems.push(Problem::Invalid(format!(
            "An event of {} minutes cannot repeat {}",
            end.duration_since(*start).as_mins(),
            repeat.name()
        )));
    }
    let calendar_id = calendar_id(
        parts.calendar.as_ref(),
        context.calendars,
        context.default_calendar_id,
    );
    let title = parts.title.join(" ");
    if title.is_empty() {
        problems.push(Problem::Incomplete("Add an event title".into()));
    }
    let location = part_text(parts.location, missing_location, &mut problems);
    let notes = part_text(parts.notes, missing_notes, &mut problems);
    let calendar_id = calendar_id.unwrap_or_else(|problem| {
        problems.push(problem);
        String::new()
    });
    let draft = match time {
        Ok(time) => Some(InsertLineDraft {
            title,
            time,
            calendar_id,
            location,
            notes,
            recurrence,
        }),
        Err(problem) => {
            problems.push(problem);
            None
        }
    };
    result(draft, problems)
}

/// Gives the number of days of an all-day event. A multi-day event has no time. With a time, the
/// days phrase goes back into the title at its place.
fn days_of(parts: &mut Parts<'_>) -> u32 {
    let Some(days) = parts.days.take() else {
        return 1;
    };
    if parts.time.is_none() {
        return days.count;
    }
    let position = days.position.min(parts.title.len());
    parts.title.splice(position..position, days.words);
    1
}

/// Names the marker of an empty location, so that the user sees which word started it.
fn missing_location(marker: &str) -> String {
    format!("Add a location after “{marker}”")
}

/// Names the marker of empty notes. Empty parentheses ask for text inside them.
fn missing_notes(marker: &str) -> String {
    if marker == "(" {
        "Add notes inside “( )”".into()
    } else {
        format!("Add notes after “{marker}”")
    }
}

#[cfg(test)]
mod tests;
