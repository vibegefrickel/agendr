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
