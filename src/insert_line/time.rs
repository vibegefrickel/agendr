//! The time parser of the insert line: the time word, the clock shape and the local instant.

use super::{InsertLineContext, phrases::TimeText};
use crate::model::{EventTimeInput, local_time};
use jiff::{SignedDuration, ToSpan, ZonedDateTime, civil::Time};
use tuilibr::time::{ClockWord, Meridiem};

/// Splits a time word into the start and the optional end. `None` means that the word has no
/// clock shape, so it is no time.
pub(super) fn time_range(word: &str) -> Option<(&str, Option<&str>)> {
    match word.split_once(['-', '–']) {
        Some((start, end)) => ClockWord::parse(start)
            .and_then(|_| ClockWord::parse(end))
            .map(|_| (start, Some(end))),
        None => ClockWord::parse(word).map(|_| (word, None)),
    }
}

/// A clock word and the `am` or `pm` that stands in the next word, as in `1 pm`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Clock<'a> {
    /// The clock word, with an optional attached `am` or `pm`, as in `1pm`.
    pub(super) text: &'a str,
    /// The `am` or `pm` of the next word.
    pub(super) spoken: Option<Meridiem>,
}

/// Builds the event time on the date of the context, in the zone of the app clock. A line
/// without a time gives an all-day event over `days` days.
pub(super) fn event_time(
    time: Option<TimeText<'_>>,
    days: u32,
    context: InsertLineContext<'_>,
) -> Result<EventTimeInput, String> {
    let Some((start_text, end_text)) = time else {
        let end_date_exclusive = context
            .date
            .checked_add(i64::from(days).days())
            .ok()
            .ok_or_else(|| "The all-day end date is out of range".to_owned())?;
        return EventTimeInput::all_day(context.date, end_date_exclusive);
    };
    let start = local_instant(start_text, context, false)?.timestamp();
    let end = match end_text {
        Some(end_text) => {
            if meridiem_of(start_text).is_some() != meridiem_of(end_text).is_some() {
                return Err(format!(
                    "Write am or pm after both “{}” and “{}”",
                    shown(start_text),
                    shown(end_text)
                ));
            }
            let end = local_instant(end_text, context, true)?.timestamp();
            if end <= start {
                return Err(format!(
                    "The end “{}” is not after the start “{}”",
                    end_text.text, start_text.text
                ));
            }
            end
        }
        None => {
            start + SignedDuration::from_mins(i64::from(context.event.default_duration_minutes))
        }
    };
    EventTimeInput::timed(start, end)
}

/// Gives the `am` or `pm` of a clock, attached or spoken.
fn meridiem_of(clock: Clock<'_>) -> Option<Meridiem> {
    ClockWord::parse(clock.text)
        .and_then(|word| word.meridiem)
        .or(clock.spoken)
}

/// Gives the clock as the user wrote it, with a spoken `am` or `pm`.
fn shown(clock: Clock<'_>) -> String {
    match clock.spoken {
        Some(Meridiem::Am) => format!("{} am", clock.text),
        Some(Meridiem::Pm) => format!("{} pm", clock.text),
        None => clock.text.to_owned(),
    }
}

/// Gives the instant of a clock time on the date of the context. An end of `24`, `24:00`, `0`,
/// `00:00` or `12am` is the first instant of the day after the date. In a DST overlap, the earlier instant wins. A
/// time in a DST gap does not exist, so it is an error.
fn local_instant(
    clock: Clock<'_>,
    context: InsertLineContext<'_>,
    end: bool,
) -> Result<ZonedDateTime, String> {
    let text = clock.text;
    let (date, time, day_end) = match ClockWord::parse(text) {
        Some(ClockWord {
            hour: 24,
            minute: 0,
            meridiem: None,
        }) if end => (context.date.tomorrow().ok(), Some(Time::midnight()), true),
        Some(word) if end && word.time(clock.spoken) == Some(Time::midnight()) => {
            (context.date.tomorrow().ok(), Some(Time::midnight()), true)
        }
        Some(word) => (Some(context.date), word.time(clock.spoken), false),
        None => (None, None, false),
    };
    let (Some(date), Some(time)) = (date, time) else {
        return Err(format!("“{text}” is not a valid time"));
    };
    let start = if day_end {
        local_time::start_of_day(context.zone, date)
    } else {
        local_time::resolve(context.zone, date.to_datetime(time)).earliest()
    };
    start.ok_or_else(|| {
        format!(
            "“{text}” does not exist on {} in this time zone",
            date.strftime("%a %-d %b %Y")
        )
    })
}
