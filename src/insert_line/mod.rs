//! The insert line parser. One line of text describes a new event on the active date. The line
//! never parses a date, and the caller gives all context, so the result never depends on the
//! machine clock or `EventKit`.
//!
//! German and English phrases start the parts, anywhere in the line: a time (`um 12`, `12 Uhr`,
//! `from 12 to 14`, `12-14`), a location (`im`, `in`, `bei`, `at`, `@`), the notes (`( … )`, `/`)
//! and a calendar (`im Kalender`, `in Kalender`, `in calendar`). The other words are the title.
//! The first phrase of a part starts it, and the part runs to the next phrase, marker or
//! parenthesis. The `/` notes run to the end of the line.

mod calendar;
mod lexer;
mod phrases;
mod result;
mod time;

use crate::{app::ClockZone, config::EventConfig, model::CalendarInfo};
use calendar::calendar_id;
use chrono::NaiveDate;
use lexer::{part_text, split};
pub use result::{InsertLineDraft, InsertLineParseResult, InsertLineStatus};
use result::{Problem, result};
use time::event_time;

/// The app state that the parser reads.
#[derive(Debug, Clone, Copy)]
pub struct InsertLineContext<'a> {
    /// The active date. The new event goes on this date.
    pub date: NaiveDate,
    /// The zone of the app clock. Times parse in this zone.
    pub zone: ClockZone,
    /// The defaults for the length and the start time of the new event.
    pub event: &'a EventConfig,
    /// The calendars that a name in the line can select.
    pub calendars: &'a [CalendarInfo],
    /// The calendar of a line without a name. `None` picks the first calendar that takes events.
    pub default_calendar_id: Option<&'a str>,
}

/// Parses an insert line into a draft on the date of the context.
pub fn parse(input: &str, context: InsertLineContext<'_>) -> InsertLineParseResult {
    let parts = split(input);
    let mut problems = vec![];
    let time = event_time(parts.time, context).map_err(Problem::Invalid);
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
        }),
        Err(problem) => {
            problems.push(problem);
            None
        }
    };
    result(draft, problems)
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
