//! The insert line parser. One line of text describes a new event on the active date. The line
//! never parses a date, and the caller gives all context, so the result never depends on the
//! machine clock or `EventKit`.
//!
//! The grammar is `[HH:MM[-HH:MM]] title [@ location] [/ notes] [IN calendar]`. The first marker
//! of a kind starts its part, and each part runs to the next part or to the end of the line.

use crate::{
    app::ClockZone,
    config::EventConfig,
    model::{CalendarInfo, EventTimeInput},
};
use chrono::{DateTime, Duration, NaiveDate, NaiveTime, TimeZone as _, Utc};

/// The app state that the parser reads.
#[derive(Debug, Clone, Copy)]
pub struct InsertLineContext<'a> {
    /// The active date. The new event goes on this date.
    pub date: NaiveDate,
    /// The zone of the app clock. Times parse in this zone.
    pub zone: ClockZone,
    pub event: &'a EventConfig,
    pub calendars: &'a [CalendarInfo],
}

/// The event that an insert line describes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertLineDraft {
    pub title: String,
    pub time: EventTimeInput,
    /// The ID is empty when the calendar does not resolve. The status is then not `Ready`.
    pub calendar_id: String,
    pub location: Option<String>,
    pub notes: Option<String>,
}

/// Tells if the draft is ready to save, or why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertLineStatus {
    Ready,
    Incomplete,
    Invalid,
}

/// The parse result and the warnings that the preview shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertLineParseResult {
    pub status: InsertLineStatus,
    /// The draft is present when the time resolves. An incomplete line and a line with an
    /// unknown calendar also have a draft, so that the preview and the full editor can show it.
    pub draft: Option<InsertLineDraft>,
    /// The errors come first, then the parts that are missing.
    pub warnings: Vec<String>,
}

/// One problem of a line. An incomplete line can become valid with more text.
#[derive(Debug)]
enum Problem {
    Incomplete(String),
    Invalid(String),
}

/// The part of the line that a word goes into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Title,
    Location,
    Notes,
    Calendar,
}

/// The words of a line, sorted into the parts. A part that is `None` has no marker.
#[derive(Debug, Default)]
struct Parts<'a> {
    time: Option<&'a str>,
    title: Vec<&'a str>,
    location: Option<Vec<&'a str>>,
    notes: Option<Vec<&'a str>>,
    calendar: Option<Vec<&'a str>>,
}

impl<'a> Parts<'a> {
    /// Gives the word list of `part`, so that the split needs no match per word.
    fn words(&mut self, part: Part) -> &mut Vec<&'a str> {
        match part {
            Part::Title => &mut self.title,
            Part::Location => self.location.get_or_insert_default(),
            Part::Notes => self.notes.get_or_insert_default(),
            Part::Calendar => self.calendar.get_or_insert_default(),
        }
    }

    /// Tells if a marker already started `part`.
    fn started(&self, part: Part) -> bool {
        match part {
            Part::Title => true,
            Part::Location => self.location.is_some(),
            Part::Notes => self.notes.is_some(),
            Part::Calendar => self.calendar.is_some(),
        }
    }
}

/// Parses an insert line into a draft on the date of the context.
pub fn parse(input: &str, context: InsertLineContext<'_>) -> InsertLineParseResult {
    let parts = split(input);
    let mut problems = vec![];
    let time = event_time(parts.time, context).map_err(Problem::Invalid);
    let calendar_id = calendar_id(parts.calendar.as_deref(), context.calendars);
    let title = parts.title.join(" ");
    if title.is_empty() {
        problems.push(Problem::Incomplete("Add an event title".into()));
    }
    let location = part_text(parts.location, "Add a location after “@”", &mut problems);
    let notes = part_text(parts.notes, "Add notes after “/”", &mut problems);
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

/// Sorts the words into the parts. Only the first word can be the time. A marker that starts
/// a word also starts its part, so `@Cafe` gives the location "Cafe". A marker of a part that
/// already started stays text, so the notes can hold a `/`.
fn split(input: &str) -> Parts<'_> {
    let mut parts = Parts::default();
    let mut current = Part::Title;
    for (index, word) in input.split_whitespace().enumerate() {
        if index == 0 && time_range(word).is_some() {
            parts.time = Some(word);
            continue;
        }
        let marker = if word == "IN" {
            Some((Part::Calendar, ""))
        } else if let Some(rest) = word.strip_prefix('@') {
            Some((Part::Location, rest))
        } else {
            word.strip_prefix('/').map(|rest| (Part::Notes, rest))
        };
        match marker {
            Some((part, rest)) if !parts.started(part) => {
                current = part;
                let words = parts.words(part);
                if !rest.is_empty() {
                    words.push(rest);
                }
            }
            _ => parts.words(current).push(word),
        }
    }
    parts
}

/// Joins the words of an optional part. A marker without text is an incomplete line.
fn part_text(
    words: Option<Vec<&str>>,
    missing: &str,
    problems: &mut Vec<Problem>,
) -> Option<String> {
    let text = words?.join(" ");
    if text.is_empty() {
        problems.push(Problem::Incomplete(missing.into()));
        return None;
    }
    Some(text)
}

/// Builds the result. An error makes the line invalid, a missing part makes it incomplete.
fn result(draft: Option<InsertLineDraft>, problems: Vec<Problem>) -> InsertLineParseResult {
    let (mut warnings, mut missing) = (vec![], vec![]);
    for problem in problems {
        match problem {
            Problem::Invalid(warning) => warnings.push(warning),
            Problem::Incomplete(warning) => missing.push(warning),
        }
    }
    let status = if !warnings.is_empty() {
        InsertLineStatus::Invalid
    } else if !missing.is_empty() {
        InsertLineStatus::Incomplete
    } else {
        InsertLineStatus::Ready
    };
    warnings.append(&mut missing);
    InsertLineParseResult {
        status,
        draft,
        warnings,
    }
}

/// Splits a time word into the start and the optional end. `None` means that the word is not
/// a time, so it belongs to the title.
fn time_range(word: &str) -> Option<(&str, Option<&str>)> {
    match word.split_once(['-', '–']) {
        Some((start, end)) => clock_shape(start)
            .and(clock_shape(end))
            .map(|_| (start, Some(end))),
        None => clock_shape(word).map(|_| (word, None)),
    }
}

/// Reads the hours and the minutes of `H`, `HH`, `H:MM` or `HH:MM`. The values are not checked.
fn clock_shape(text: &str) -> Option<(u32, u32)> {
    let digits = |part: &str, shortest: usize| {
        (shortest..=2).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_digit())
    };
    let (hours, minutes) = text.split_once(':').unwrap_or((text, "00"));
    if !digits(hours, 1) || !digits(minutes, 2) {
        return None;
    }
    Some((hours.parse().ok()?, minutes.parse().ok()?))
}

/// Builds the event time on the date of the context, in the zone of the app clock. A line
/// without a time gives an all-day event.
fn event_time(
    word: Option<&str>,
    context: InsertLineContext<'_>,
) -> Result<EventTimeInput, String> {
    let Some((start_text, end_text)) = word.and_then(time_range) else {
        let end_date_exclusive = context
            .date
            .succ_opt()
            .ok_or_else(|| "The all-day end date is out of range".to_owned())?;
        return EventTimeInput::all_day(context.date, end_date_exclusive);
    };
    let start = local_instant(start_text, context, false)?;
    let end = match end_text {
        Some(end_text) => {
            let end = local_instant(end_text, context, true)?;
            if end <= start {
                return Err(format!(
                    "The end “{end_text}” is not after the start “{start_text}”"
                ));
            }
            end
        }
        None => start + Duration::minutes(i64::from(context.event.default_duration_minutes)),
    };
    EventTimeInput::timed(start.with_timezone(&Utc), end.with_timezone(&Utc))
}

/// Gives the instant of a clock time on the date of the context. An end of `24` or `24:00` is
/// the midnight after the date. In a DST overlap, the earlier instant wins. A time in a DST gap
/// does not exist, so it is an error.
fn local_instant(
    text: &str,
    context: InsertLineContext<'_>,
    end: bool,
) -> Result<DateTime<ClockZone>, String> {
    let (date, time) = match clock_shape(text) {
        Some((24, 0)) if end => (context.date.succ_opt(), Some(NaiveTime::MIN)),
        Some((hours, minutes)) => (
            Some(context.date),
            NaiveTime::from_hms_opt(hours, minutes, 0),
        ),
        None => (None, None),
    };
    let (Some(date), Some(time)) = (date, time) else {
        return Err(format!("“{text}” is not a valid time"));
    };
    context
        .zone
        .from_local_datetime(&date.and_time(time))
        .earliest()
        .ok_or_else(|| {
            format!(
                "“{text}” does not exist on {} in this time zone",
                date.format("%a %-d %b %Y")
            )
        })
}

/// Finds the calendar of the line. Without a name, the first calendar that takes new events
/// wins. A name matches as a substring without case, and an exact title wins over a substring.
fn calendar_id(name: Option<&[&str]>, calendars: &[CalendarInfo]) -> Result<String, Problem> {
    let writable = || {
        calendars
            .iter()
            .filter(|calendar| calendar.permissions.can_create_events)
    };
    let Some(name) = name else {
        return writable()
            .next()
            .map(|calendar| calendar.id.clone())
            .ok_or_else(|| Problem::Invalid("No calendar takes new events".into()));
    };
    let name = name.join(" ");
    if name.is_empty() {
        return Err(Problem::Incomplete("Add a calendar name after “IN”".into()));
    }
    let needle = name.to_lowercase();
    let matches = |calendar: &&CalendarInfo| calendar.title.to_lowercase().contains(&needle);
    let found = writable().filter(matches).collect::<Vec<_>>();
    let exact = found
        .iter()
        .copied()
        .filter(|calendar| calendar.title.to_lowercase() == needle)
        .collect::<Vec<_>>();
    let candidates = if exact.is_empty() { found } else { exact };
    match candidates.as_slice() {
        [calendar] => Ok(calendar.id.clone()),
        [] if calendars.iter().any(|calendar| matches(&calendar)) => {
            Err(Problem::Invalid(format!("Calendar “{name}” is read-only")))
        }
        [] => Err(Problem::Invalid(format!("Calendar “{name}” was not found"))),
        several => Err(Problem::Invalid(format!(
            "Calendar “{name}” is ambiguous: {}",
            calendar_names(several)
        ))),
    }
}

/// Lists the titles of the matching calendars. A title that occurs more than once gets its
/// account, so that the user sees which calendars match.
fn calendar_names(calendars: &[&CalendarInfo]) -> String {
    calendars
        .iter()
        .map(|calendar| {
            let repeated = calendars
                .iter()
                .filter(|other| other.title == calendar.title)
                .count()
                > 1;
            if repeated && !calendar.account.is_empty() {
                format!("{} ({})", calendar.title, calendar.account)
            } else {
                calendar.title.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests;
