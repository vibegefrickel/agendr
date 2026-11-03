//! The text forms of alarms: the alarm list syntax, the duration labels and absolute times.

use super::AlarmValidationError;
use crate::model::Alarm;
use chrono::{DateTime, LocalResult, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;

/// The local time of an absolute alarm, or both instants of an ambiguous local time.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum AbsoluteResolution {
    Single(DateTime<Utc>),
    Ambiguous(DateTime<Utc>, DateTime<Utc>),
}

/// Parses an alarm list such as `5m, 1h, @2026-09-01T09:00:00Z`. `none` or no text gives no
/// alarms.
pub fn parse_alarms(text: &str) -> Result<Vec<Alarm>, String> {
    if text.trim().is_empty() || text.trim().eq_ignore_ascii_case("none") {
        return Ok(vec![]);
    }
    text.split(',')
        .map(|item| {
            let item = item.trim();
            if let Some(date) = item.strip_prefix('@') {
                let absolute = DateTime::parse_from_rfc3339(date)
                    .ok()
                    .ok_or_else(|| format!("Invalid absolute alert: {item}"))?;
                return Ok(Alarm {
                    relative_seconds: None,
                    absolute_date: Some(absolute.with_timezone(&Utc)),
                    is_editable: true,
                });
            }
            // Split off the last character, not the last byte: a byte split panics on "5ü".
            let unit_start = item
                .char_indices()
                .next_back()
                .map_or(0, |(index, _)| index);
            let (number, unit) = item.split_at(unit_start);
            let amount: i64 = number
                .parse()
                .ok()
                .ok_or_else(|| format!("Invalid alert: {item}"))?;
            if amount < 0 {
                return Err(format!("Alert must be at or before the event: {item}"));
            }
            let multiplier = match unit.to_ascii_lowercase().as_str() {
                "m" => 60,
                "h" => 3600,
                "d" => 86400,
                _ => return Err(format!("Alert unit must be m, h, or d: {item}")),
            };
            let seconds = amount
                .checked_mul(multiplier)
                .ok_or_else(|| format!("Alert is too large: {item}"))?;
            Ok(Alarm {
                relative_seconds: Some(-seconds),
                absolute_date: None,
                is_editable: true,
            })
        })
        .collect()
}

/// Parses the text of the custom input. It must hold exactly one relative alarm.
pub(super) fn parse_relative_alarm_duration(text: &str) -> Result<i64, String> {
    let alarm = parse_alarms(text)?;
    match alarm.as_slice() {
        [
            Alarm {
                relative_seconds: Some(seconds),
                absolute_date: None,
                ..
            },
        ] if *seconds <= 0 => Ok(*seconds),
        _ => Err("Custom alarm must be one relative duration such as 5m, 2h, or 1d".into()),
    }
}

/// Gives an offset in the largest whole unit, in the syntax that `parse_alarms` reads.
pub(super) fn relative_duration_text(relative_seconds: i64) -> String {
    let seconds = relative_seconds.unsigned_abs();
    if seconds == 0 {
        "0m".into()
    } else if seconds.is_multiple_of(86_400) {
        format!("{}d", seconds / 86_400)
    } else if seconds.is_multiple_of(3_600) {
        format!("{}h", seconds / 3_600)
    } else {
        format!("{}m", seconds / 60)
    }
}

/// Gives the label of a relative alarm in the alarm row.
pub(super) fn relative_alarm_label(relative_seconds: i64) -> String {
    if relative_seconds == 0 {
        "At event time".into()
    } else {
        let duration = relative_duration_text(relative_seconds);
        format!("{duration} before")
    }
}

/// Gives the label of an absolute alarm in the zone of the event, or in UTC when the zone is
/// not valid.
pub(super) fn format_absolute_alarm(date_time: DateTime<Utc>, time_zone: &str) -> String {
    let rendered = alarm_time_zone(time_zone).map_or_else(
        |_| date_time.format("%-d %b %Y, %H:%M UTC").to_string(),
        |zone| {
            date_time
                .with_timezone(&zone)
                .format("%-d %b %Y, %H:%M")
                .to_string()
        },
    );
    format!("{rendered} (absolute)")
}

/// Reads the zone of the event. An absolute alarm needs a named zone to show a local time.
/// Gives the UTC offset of `date_time` in `time_zone`, so the two choices of an ambiguous local
/// time differ. An unknown zone gives the UTC offset.
pub(super) fn zone_offset(date_time: DateTime<Utc>, time_zone: &str) -> String {
    alarm_time_zone(time_zone).map_or_else(
        |_| date_time.format("%z").to_string(),
        |zone| date_time.with_timezone(&zone).format("%z").to_string(),
    )
}

fn alarm_time_zone(name: &str) -> Result<Tz, AlarmValidationError> {
    name.parse::<Tz>()
        .ok()
        .ok_or(AlarmValidationError::InvalidTimeZone)
}

/// Gives the date text and the time text of an absolute alarm in the zone of the event.
pub(super) fn absolute_edit_buffers(
    date_time: DateTime<Utc>,
    time_zone: &str,
) -> Result<(String, String), AlarmValidationError> {
    let zone = alarm_time_zone(time_zone)?;
    let local = date_time.with_timezone(&zone);
    Ok((
        local.format("%Y-%m-%d").to_string(),
        local.format("%H:%M").to_string(),
    ))
}

/// Resolves the typed local date and time in the zone of the event. A local time in a DST gap
/// gives an error. A local time in a DST overlap gives both instants.
pub(super) fn resolve_absolute_alarm(
    date_buffer: &str,
    time_buffer: &str,
    time_zone: &str,
) -> Result<AbsoluteResolution, AlarmValidationError> {
    let date = NaiveDate::parse_from_str(date_buffer.trim(), "%Y-%m-%d")
        .ok()
        .ok_or(AlarmValidationError::InvalidDate)?;
    let time = NaiveTime::parse_from_str(time_buffer.trim(), "%H:%M")
        .ok()
        .ok_or(AlarmValidationError::InvalidTime)?;
    let zone = alarm_time_zone(time_zone)?;
    match zone.from_local_datetime(&date.and_time(time)) {
        LocalResult::Single(value) => Ok(AbsoluteResolution::Single(value.with_timezone(&Utc))),
        LocalResult::None => Err(AlarmValidationError::NonexistentLocalTime),
        LocalResult::Ambiguous(first, second) => Ok(AbsoluteResolution::Ambiguous(
            first.with_timezone(&Utc),
            second.with_timezone(&Utc),
        )),
    }
}
