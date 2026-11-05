//! The text of dates, times and alarms.

use crate::app::{App, ClockZone};
use chrono::{DateTime, Datelike, Duration, NaiveDate, Weekday};

/// Gives the ISO week of a row that starts on `first_day`. A row that starts on Sunday takes
/// the week of its Monday, because the ISO week starts on Monday.
pub(in crate::ui) fn iso_week_of_row(first_day: NaiveDate) -> u32 {
    let anchor = if first_day.weekday() == Weekday::Sun {
        first_day + Duration::days(1)
    } else {
        first_day
    };
    anchor.iso_week().week()
}

/// Describes an alarm for the details: the lead time, or the absolute date in the zone.
pub(in crate::ui) fn format_alarm(alarm: &crate::model::Alarm, zone: ClockZone) -> String {
    if let Some(seconds) = alarm.relative_seconds {
        let seconds = seconds.abs();
        if seconds % 86400 == 0 {
            format!("{} day(s) before", seconds / 86400)
        } else if seconds % 3600 == 0 {
            format!("{} hour(s) before", seconds / 3600)
        } else {
            format!("{} minute(s) before", seconds / 60)
        }
    } else {
        alarm
            .absolute_date
            .map(|date| {
                date.with_timezone(&zone)
                    .format("%Y-%m-%d %H:%M")
                    .to_string()
            })
            .unwrap_or_default()
    }
}

/// Formats a time of day in the 12-hour or the 24-hour form of the config.
pub(in crate::ui) fn time_text(app: &App, time: &DateTime<ClockZone>) -> String {
    if app.config.time_format.eq_ignore_ascii_case("12h") {
        time.format("%-I:%M %p").to_string()
    } else {
        time.format("%H:%M").to_string()
    }
}

/// Formats the label of a full hour in the form of the config, right-aligned to one width.
pub(in crate::ui) fn hour_text(app: &App, hour: u32) -> String {
    if app.config.time_format.eq_ignore_ascii_case("12h") {
        let suffix = if hour < 12 { "AM" } else { "PM" };
        let display = match hour % 12 {
            0 => 12,
            value => value,
        };
        format!("{display:>2} {suffix}")
    } else {
        format!("{hour:02}:00")
    }
}
