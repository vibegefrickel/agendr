//! The offline Quick Add parser. The caller gives all context, the zone included, so the result
//! never depends on the machine clock or `EventKit`.

use crate::{
    app::ClockZone,
    config::EventConfig,
    model::{
        Alarm, CalendarInfo, EventTimeInput, RecurrenceFrequency, RecurrenceRule, weekday_code,
    },
};
use chrono::{
    DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc, Weekday,
};

/// The event that a Quick Add line describes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickAddDraft {
    pub title: String,
    pub time: EventTimeInput,
    pub calendar_id: String,
    pub location: String,
    pub notes: String,
    pub recurrence: Vec<RecurrenceRule>,
    pub alarms: Vec<Alarm>,
}

/// Tells if the draft is ready to save, or why not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuickAddStatus {
    Ready,
    Incomplete,
    Ambiguous,
    Invalid,
}

/// The parse result with the recognized tokens and the warnings that the preview shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuickAddParseResult {
    pub status: QuickAddStatus,
    pub draft: Option<QuickAddDraft>,
    pub recognized_tokens: Vec<String>,
    pub warnings: Vec<String>,
}

/// The app state that the parser reads.
#[derive(Debug, Clone, Copy)]
pub struct QuickAddContext<'a> {
    /// The current time in the zone of the app clock. Dates and times parse in this zone.
    pub reference: DateTime<ClockZone>,
    pub selected_date: NaiveDate,
    pub event: &'a EventConfig,
    pub calendars: &'a [CalendarInfo],
}

/// Parses a Quick Add line. The control tokens go first, then the dates and the all-day word,
/// then the times. The words that remain are the title.
pub fn parse(input: &str, context: QuickAddContext<'_>) -> QuickAddParseResult {
    let mut words = lex(input);
    let mut recognized = vec![];
    let controls = match take_controls(&mut words, context.calendars, &mut recognized) {
        Ok(controls) => controls,
        Err(result) => return *result,
    };
    let Controls {
        calendar_id,
        location,
        mut recurrence,
        alarms,
    } = controls;

    let (date, all_day) =
        match take_dates(&mut words, context.reference.date_naive(), &mut recognized) {
            Ok(found) => found,
            Err(message) => return invalid(recognized, vec![message]),
        };
    let (time, range_end) = match take_times(&mut words, &mut recognized) {
        Ok(found) => found,
        Err(message) => return invalid(recognized, vec![message]),
    };
    let title = words
        .iter()
        .filter(|word| !word.used)
        .map(|word| word.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_owned();
    if title.is_empty() {
        return QuickAddParseResult {
            status: QuickAddStatus::Incomplete,
            draft: None,
            recognized_tokens: recognized,
            warnings: vec!["Add an event title".into()],
        };
    }
    let Some(calendar_id) = calendar_id.or_else(|| {
        context
            .calendars
            .iter()
            .find(|calendar| calendar.permissions.can_create_events)
            .map(|calendar| calendar.id.clone())
    }) else {
        return invalid(recognized, vec!["No writable calendar is available".into()]);
    };
    let date = date.unwrap_or(context.selected_date);
    // Like Calendar.app, a weekly repeat without days repeats on the weekday of the start. The
    // event form can edit only a weekly rule with days.
    for rule in &mut recurrence {
        if rule.frequency == RecurrenceFrequency::Weekly && rule.days_of_week.is_empty() {
            rule.days_of_week = vec![weekday_code(date.weekday()).into()];
        }
    }
    if all_day && !alarms.is_empty() {
        return invalid(
            recognized,
            vec!["Relative reminders for all-day events are not supported yet".into()],
        );
    }
    let zone = context.reference.timezone();
    let time = match event_time(zone, date, time, range_end, all_day, context.event) {
        Ok(time) => time,
        Err(message) => return invalid(recognized, vec![message]),
    };
    QuickAddParseResult {
        status: QuickAddStatus::Ready,
        draft: Some(QuickAddDraft {
            title,
            time,
            calendar_id,
            location,
            notes: String::new(),
            recurrence,
            alarms,
        }),
        recognized_tokens: recognized,
        warnings: vec![],
    }
}

/// The values of the control tokens: `#calendar`, `@location`, `/repeat:` and `/alert:`.
struct Controls {
    calendar_id: Option<String>,
    location: String,
    recurrence: Vec<RecurrenceRule>,
    alarms: Vec<Alarm>,
}

/// Marks the control tokens. An unknown or ambiguous value gives the final parse result.
fn take_controls(
    words: &mut [Word],
    calendars: &[CalendarInfo],
    recognized: &mut Vec<String>,
) -> Result<Controls, Box<QuickAddParseResult>> {
    let mut calendar_id = None;
    let mut location = String::new();
    let mut recurrence = vec![];
    let mut alarms = vec![];
    for word in words {
        if word.used {
            continue;
        }
        if let Some(value) = word.text.strip_prefix('#') {
            let matches = calendars
                .iter()
                .filter(|calendar| calendar.title.eq_ignore_ascii_case(value))
                .collect::<Vec<_>>();
            word.used = true;
            recognized.push(format!("calendar:{value}"));
            match matches.as_slice() {
                [calendar] => calendar_id = Some(calendar.id.clone()),
                [] => return Err(reject(recognized, "Calendar was not found")),
                _ => {
                    let warning = format!("Calendar “{value}” is ambiguous");
                    return Err(Box::new(ambiguous(
                        std::mem::take(recognized),
                        vec![warning],
                    )));
                }
            }
        } else if let Some(value) = word.text.strip_prefix('@') {
            if value.is_empty() {
                return Err(reject(recognized, "Location is empty"));
            }
            location = value.into();
            word.used = true;
            recognized.push(format!("location:{value}"));
        } else if let Some(value) = word.text.strip_prefix("/repeat:") {
            let Some(frequency) = repeat_frequency(value) else {
                return Err(reject(recognized, "Unsupported repeat value"));
            };
            recurrence.push(RecurrenceRule {
                frequency,
                interval: 1,
                days_of_week: vec![],
                occurrence_count: None,
                end_date: None,
            });
            word.used = true;
            recognized.push(format!("repeat:{value}"));
        } else if let Some(value) = word.text.strip_prefix("/alert:") {
            let Some(seconds) = parse_alarm(value) else {
                return Err(reject(recognized, "Invalid alert value"));
            };
            alarms.push(Alarm {
                relative_seconds: Some(-seconds),
                absolute_date: None,
                is_editable: true,
            });
            word.used = true;
            recognized.push(format!("alert:{value}"));
        }
    }
    Ok(Controls {
        calendar_id,
        location,
        recurrence,
        alarms,
    })
}

/// The invalid result of a control token. The tokens so far move into the result.
fn reject(recognized: &mut Vec<String>, warning: &str) -> Box<QuickAddParseResult> {
    Box::new(invalid(std::mem::take(recognized), vec![warning.into()]))
}

/// The frequency of a `/repeat:` value, in any letter case.
fn repeat_frequency(value: &str) -> Option<RecurrenceFrequency> {
    match value.to_ascii_lowercase().as_str() {
        "daily" => Some(RecurrenceFrequency::Daily),
        "weekly" => Some(RecurrenceFrequency::Weekly),
        "monthly" => Some(RecurrenceFrequency::Monthly),
        "yearly" => Some(RecurrenceFrequency::Yearly),
        _ => None,
    }
}

/// Marks the date words. Returns the date and the all-day flag.
fn take_dates(
    words: &mut [Word],
    today: NaiveDate,
    recognized: &mut Vec<String>,
) -> Result<(Option<NaiveDate>, bool), String> {
    let mut date = None;
    let mut all_day = false;
    for word in words {
        if word.used {
            continue;
        }
        if is_all_day(&word.text) {
            all_day = true;
            word.used = true;
            recognized.push("all-day".into());
            continue;
        }
        let parsed = parse_absolute_date(&word.text)
            .or_else(|| parse_relative_date(&word.text, today))
            .map(|value| (value, "date"))
            .or_else(|| parse_weekday(&word.text, today).map(|value| (value, "weekday")));
        if let Some((value, kind)) = parsed {
            if date.replace(value).is_some() {
                return Err("Conflicting dates".into());
            }
            word.used = true;
            recognized.push(format!("{kind}:{}", word.text));
        }
    }
    Ok((date, all_day))
}

/// Marks the time words. Returns the start time and the range end.
fn take_times(
    words: &mut [Word],
    recognized: &mut Vec<String>,
) -> Result<(Option<NaiveTime>, Option<NaiveTime>), String> {
    let mut time = None;
    let mut range_end = None;
    for word in words {
        if word.used {
            continue;
        }
        if let Some((start, end)) = parse_range(&word.text) {
            if time.replace(start).is_some() || range_end.replace(end).is_some() {
                return Err("Conflicting times".into());
            }
            if end <= start {
                return Err("End time must be after start time".into());
            }
            word.used = true;
            recognized.push(format!("time:{}", word.text));
            continue;
        }
        if looks_like_time(&word.text) {
            let Some(value) = parse_time(&word.text) else {
                return Err(format!("Invalid time: {}", word.text));
            };
            if time.replace(value).is_some() {
                return Err("Conflicting times".into());
            }
            word.used = true;
            recognized.push(format!("time:{}", word.text));
        }
    }
    Ok((time, range_end))
}

/// Builds the event time from the parsed date and times, in the zone of the app clock.
fn event_time(
    zone: ClockZone,
    date: NaiveDate,
    time: Option<NaiveTime>,
    range_end: Option<NaiveTime>,
    all_day: bool,
    event: &EventConfig,
) -> Result<EventTimeInput, String> {
    if all_day {
        let Some(end_date_exclusive) = date.checked_add_signed(Duration::days(1)) else {
            return Err("All-day end date is out of range".into());
        };
        return EventTimeInput::all_day(date, end_date_exclusive);
    }
    let start_time = time.unwrap_or_else(|| default_time(event));
    let Some(start) = local_datetime(zone, date, start_time) else {
        return Err("Time is invalid in the local timezone".into());
    };
    let end = if let Some(end_time) = range_end {
        local_datetime(zone, date, end_time)
    } else {
        Some(start + Duration::minutes(i64::from(event.default_duration_minutes)))
    };
    let Some(end) = end else {
        return Err("End time is invalid in the local timezone".into());
    };
    EventTimeInput::timed(start.with_timezone(&Utc), end.with_timezone(&Utc))
}

/// A word of the input. A parse step marks each word that it takes as used.
#[derive(Debug)]
struct Word {
    text: String,
    used: bool,
}

/// Splits the input at whitespace. A quoted `#"..."` or `@"..."` stays one word.
fn lex(input: &str) -> Vec<Word> {
    let mut out = vec![];
    let mut chars = input.chars().peekable();
    while chars.peek().is_some() {
        while chars
            .peek()
            .is_some_and(|character| character.is_whitespace())
        {
            chars.next();
        }
        let Some(first) = chars.next() else { break };
        let mut value = String::new();
        value.push(first);
        if matches!(first, '#' | '@') && chars.peek() == Some(&'"') {
            chars.next();
            for character in chars.by_ref() {
                if character == '"' {
                    break;
                }
                value.push(character);
            }
        } else {
            while let Some(character) = chars.next_if(|character| !character.is_whitespace()) {
                value.push(character);
            }
        }
        out.push(Word {
            text: value,
            used: false,
        });
    }
    out
}
fn invalid(recognized_tokens: Vec<String>, warnings: Vec<String>) -> QuickAddParseResult {
    QuickAddParseResult {
        status: QuickAddStatus::Invalid,
        draft: None,
        recognized_tokens,
        warnings,
    }
}
fn ambiguous(recognized_tokens: Vec<String>, warnings: Vec<String>) -> QuickAddParseResult {
    QuickAddParseResult {
        status: QuickAddStatus::Ambiguous,
        draft: None,
        recognized_tokens,
        warnings,
    }
}
fn parse_absolute_date(value: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(value, "%Y-%m-%d")
        .ok()
        .or_else(|| NaiveDate::parse_from_str(value, "%d.%m.%Y").ok())
}
fn parse_relative_date(value: &str, today: NaiveDate) -> Option<NaiveDate> {
    match value.to_ascii_lowercase().as_str() {
        "today" | "heute" => Some(today),
        "tomorrow" | "morgen" => Some(today + Duration::days(1)),
        "yesterday" => Some(today - Duration::days(1)),
        _ => None,
    }
}
fn parse_weekday(value: &str, today: NaiveDate) -> Option<NaiveDate> {
    let target = match value.to_ascii_lowercase().as_str() {
        "monday" | "mon" | "montag" => Weekday::Mon,
        "tuesday" | "tue" | "dienstag" => Weekday::Tue,
        "wednesday" | "wed" | "mittwoch" => Weekday::Wed,
        "thursday" | "thu" | "donnerstag" => Weekday::Thu,
        "friday" | "fri" | "freitag" => Weekday::Fri,
        "saturday" | "sat" | "samstag" => Weekday::Sat,
        "sunday" | "sun" | "sonntag" => Weekday::Sun,
        _ => return None,
    };
    let delta = (i64::from(target.num_days_from_monday())
        - i64::from(today.weekday().num_days_from_monday())
        + 7)
        % 7;
    Some(today + Duration::days(if delta == 0 { 7 } else { delta }))
}
fn parse_time(value: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(value, "%H:%M").ok()
}
/// A time word starts with a digit, so that "re:" in a title stays a word.
fn looks_like_time(value: &str) -> bool {
    value.contains(':')
        && !value.contains("//")
        && value
            .chars()
            .next()
            .is_some_and(|first| first.is_ascii_digit())
}
fn parse_range(value: &str) -> Option<(NaiveTime, NaiveTime)> {
    let (start, end) = value.split_once('-').or_else(|| value.split_once('–'))?;
    Some((parse_time(start)?, parse_time(end)?))
}
fn is_all_day(value: &str) -> bool {
    matches!(
        value.to_ascii_lowercase().as_str(),
        "all-day" | "allday" | "ganztägig"
    )
}
/// Splits the unit by character, because a byte split panics on a non-ASCII last character.
/// The count is unsigned, because an alert after the start is not an alert.
fn parse_alarm(value: &str) -> Option<i64> {
    let unit = value.chars().next_back()?;
    let count = i64::from(value.strip_suffix(unit)?.parse::<u32>().ok()?);
    let seconds = match unit {
        'm' => 60,
        'h' => 3600,
        'd' => 86400,
        _ => return None,
    };
    // A product that does not fit into i64 is not a valid alert. No product is i64::MIN,
    // because each factor has an odd divisor, so the negation at the call site is safe.
    count.checked_mul(seconds)
}
/// The start time when the config holds no valid `default_start_time`.
// Const evaluation rejects an invalid time at build time.
const FALLBACK_START: NaiveTime = NaiveTime::from_hms_opt(9, 0, 0).expect("valid fallback time");

fn default_time(config: &EventConfig) -> NaiveTime {
    NaiveTime::parse_from_str(&config.default_start_time, "%H:%M").unwrap_or(FALLBACK_START)
}
fn local_datetime(
    zone: ClockZone,
    date: NaiveDate,
    time: NaiveTime,
) -> Option<DateTime<ClockZone>> {
    match zone.from_local_datetime(&NaiveDateTime::new(date, time)) {
        chrono::LocalResult::Single(value) | chrono::LocalResult::Ambiguous(value, _) => {
            Some(value)
        }
        chrono::LocalResult::None => None,
    }
}

#[cfg(test)]
mod tests;
