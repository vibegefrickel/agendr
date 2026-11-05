//! The text syntax of the repeat rule: the parser and the sentence.

use crate::model::{RecurrenceFrequency, RecurrenceRule};

/// Parses the repeat syntax `frequency[:interval[:days]]`, for example `weekly:2:MO,TH`.
pub fn parse_recurrence(text: &str) -> Result<Vec<RecurrenceRule>, String> {
    let text = text.trim();
    if text.is_empty() || text.eq_ignore_ascii_case("none") {
        return Ok(vec![]);
    }
    let parts = text.split(':').collect::<Vec<_>>();
    let frequency = match parts[0].to_ascii_lowercase().as_str() {
        "daily" => RecurrenceFrequency::Daily,
        "weekly" => RecurrenceFrequency::Weekly,
        "monthly" => RecurrenceFrequency::Monthly,
        "yearly" => RecurrenceFrequency::Yearly,
        _ => return Err("Repeat must be none, daily, weekly, monthly, or yearly".into()),
    };
    let interval = parts
        .get(1)
        .filter(|part| !part.is_empty())
        .map(|part| part.parse::<u32>())
        .transpose()
        .ok()
        .ok_or_else(|| "Repeat interval must be a number".to_owned())?
        .unwrap_or(1);
    if interval == 0 {
        return Err("Repeat interval must be at least 1".into());
    }
    let days_of_week = parts
        .get(2)
        .map(|days| {
            days.split(',')
                .filter(|day| !day.is_empty())
                .map(str::to_ascii_uppercase)
                .collect()
        })
        .unwrap_or_default();
    Ok(vec![RecurrenceRule {
        frequency,
        interval,
        days_of_week,
        occurrence_count: None,
        end_date: None,
    }])
}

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
                .map(|day| match day.as_str() {
                    "MO" => "Monday",
                    "TU" => "Tuesday",
                    "WE" => "Wednesday",
                    "TH" => "Thursday",
                    "FR" => "Friday",
                    "SA" => "Saturday",
                    "SU" => "Sunday",
                    other => other,
                })
                .collect::<Vec<_>>()
                .join(", ");
            if interval == 1 {
                format!("Repeats every week on {names}")
            } else {
                format!("Repeats every {interval} weeks on {names}")
            }
        }
        RecurrenceFrequency::Weekly => every("week"),
        RecurrenceFrequency::Monthly => every("month"),
        RecurrenceFrequency::Yearly => every("year"),
    }
}
