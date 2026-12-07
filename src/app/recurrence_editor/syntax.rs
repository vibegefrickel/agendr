//! The text syntax of the repeat rule: the sentence.

use crate::model::{RecurrenceFrequency, RecurrenceRule};

/// Gives the sentence of the first rule, such as `Repeats every 2 weeks on Monday`.
pub fn humanize_recurrence(rules: &[RecurrenceRule]) -> String {
    let Some(rule) = rules.first() else {
        return "Does not repeat".into();
    };
    let interval = rule.interval.max(1);
    let every = |unit: &str| {
        if interval == 1 {
            format!("Repeats every {unit}")
        } else {
            format!("Repeats every {interval} {unit}s")
        }
    };
    match rule.frequency {
        RecurrenceFrequency::Daily => every("day"),
        RecurrenceFrequency::Weekly if !rule.days_of_week.is_empty() => {
            let names = rule
                .days_of_week
                .iter()
                .map(|day| weekday_name(day).unwrap_or(day))
                .collect::<Vec<_>>()
                .join(", ");
            if interval == 1 {
                format!("Repeats every week on {names}")
            } else {
                format!("Repeats every {interval} weeks on {names}")
            }
        }
        RecurrenceFrequency::Weekly => every("week"),
        RecurrenceFrequency::Monthly => with_days(every("month"), &rule.days_of_week),
        RecurrenceFrequency::Yearly => with_days(every("year"), &rule.days_of_week),
    }
}

/// Gives the English name of a plain day code such as `MO`.
fn weekday_name(code: &str) -> Option<&'static str> {
    Some(match code {
        "MO" => "Monday",
        "TU" => "Tuesday",
        "WE" => "Wednesday",
        "TH" => "Thursday",
        "FR" => "Friday",
        "SA" => "Saturday",
        "SU" => "Sunday",
        _ => return None,
    })
}

/// Gives the phrase of a day code with a week number, such as `-1SU` for "the last Sunday".
fn nth_weekday(code: &str) -> Option<String> {
    let (number, day) = code.split_at(code.len().checked_sub(2)?);
    let ordinal = match number.strip_prefix('+').unwrap_or(number) {
        "1" => "first",
        "2" => "second",
        "3" => "third",
        "4" => "fourth",
        "-1" => "last",
        _ => return None,
    };
    Some(format!("the {ordinal} {}", weekday_name(day)?))
}

/// Adds the days of a monthly or yearly rule to the sentence. A day that the sentence cannot
/// name gives "on custom days", so that the sentence never claims a plain rule. More than one
/// plain day gives "on custom days" too, because the wire has no set positions. Without them,
/// "the first weekday" reads as every weekday.
fn with_days(sentence: String, days: &[String]) -> String {
    if days.is_empty() {
        return sentence;
    }
    let plain = days
        .iter()
        .filter(|day| weekday_name(day).is_some())
        .count();
    let names: Option<Vec<String>> = days
        .iter()
        .map(|day| {
            nth_weekday(day).or_else(|| weekday_name(day).filter(|_| plain == 1).map(str::to_owned))
        })
        .collect();
    match names {
        Some(names) => format!("{sentence} on {}", names.join(", ")),
        None => format!("{sentence} on custom days"),
    }
}
