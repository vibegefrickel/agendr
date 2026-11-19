//! The time parser of the insert line: the time word, the clock shape and the local instant.

use super::{InsertLineContext, phrases::TimeText};
use crate::{app::ClockZone, model::EventTimeInput};
use chrono::{DateTime, Duration, NaiveTime, TimeZone as _, Utc};

/// Splits a time word into the start and the optional end. `None` means that the word has no
/// clock shape, so it is no time.
pub(super) fn time_range(word: &str) -> Option<(&str, Option<&str>)> {
    match word.split_once(['-', '–']) {
        Some((start, end)) => clock_shape(start)
            .and(clock_shape(end))
            .map(|_| (start, Some(end))),
        None => clock_shape(word).map(|_| (word, None)),
    }
}

/// Reads the hours and the minutes of `H`, `HH`, `H:MM` or `HH:MM`. The values can be out of range.
pub(super) fn clock_shape(text: &str) -> Option<(u32, u32)> {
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
pub(super) fn event_time(
    time: Option<TimeText<'_>>,
    context: InsertLineContext<'_>,
) -> Result<EventTimeInput, String> {
    let Some((start_text, end_text)) = time else {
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
