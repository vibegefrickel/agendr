//! The text of dates and times.

use crate::app::App;
use jiff::{
    ToSpan as _, ZonedDateTime,
    civil::{Date, Weekday},
};

/// Gives the ISO week of a row that starts on `first_day`. A row that starts on Sunday takes
/// the week of its Monday, because the ISO week starts on Monday.
pub(in crate::ui) fn iso_week_of_row(first_day: Date) -> u32 {
    let anchor = if first_day.weekday() == Weekday::Sunday {
        first_day + 1.day()
    } else {
        first_day
    };
    u32::from(anchor.iso_week_date().week().unsigned_abs())
}

/// Formats a time of day in the 12-hour or the 24-hour form of the config.
pub(in crate::ui) fn time_text(app: &App, time: &ZonedDateTime) -> String {
    if app.config.time_format.eq_ignore_ascii_case("12h") {
        time.strftime("%-I:%M %p").to_string()
    } else {
        time.strftime("%H:%M").to_string()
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
