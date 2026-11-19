use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// The period of a recurrence rule.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "camelCase")]
pub enum RecurrenceFrequency {
    /// The rule repeats every day.
    Daily,
    /// The rule repeats every week.
    #[default]
    Weekly,
    /// The rule repeats every month.
    Monthly,
    /// The rule repeats every year.
    Yearly,
}

/// One recurrence rule of an event. `days_of_week` holds iCalendar codes (`MO` to `SU`).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct RecurrenceRule {
    /// The period of the rule.
    pub frequency: RecurrenceFrequency,
    /// The number of periods between two occurrences.
    #[serde(default = "one")]
    pub interval: u32,
    /// The weekdays as iCalendar codes. An empty list means the weekday of the start.
    #[serde(default)]
    pub days_of_week: Vec<String>,
    /// The total number of occurrences. `None` means no count limit.
    pub occurrence_count: Option<u32>,
    /// The end of the rule in UTC. `None` means no end date.
    pub end_date: Option<DateTime<Utc>>,
}

/// A rule without an interval repeats every period.
fn one() -> u32 {
    1
}

/// Gives the iCalendar code (`MO` to `SU`) that `RecurrenceRule::days_of_week` holds.
pub fn weekday_code(day: chrono::Weekday) -> &'static str {
    match day {
        chrono::Weekday::Mon => "MO",
        chrono::Weekday::Tue => "TU",
        chrono::Weekday::Wed => "WE",
        chrono::Weekday::Thu => "TH",
        chrono::Weekday::Fri => "FR",
        chrono::Weekday::Sat => "SA",
        chrono::Weekday::Sun => "SU",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::assert_wire_round_trip;
    use chrono::TimeZone;

    #[test]
    fn recurrence_rule_round_trips_with_camel_case_fields() {
        let rule = RecurrenceRule {
            frequency: RecurrenceFrequency::Weekly,
            interval: 2,
            days_of_week: vec!["MO".into(), "TH".into()],
            occurrence_count: None,
            end_date: Some(Utc.with_ymd_and_hms(2026, 12, 31, 23, 0, 0).unwrap()),
        };
        assert_wire_round_trip(
            &rule,
            serde_json::json!({
                "frequency": "weekly",
                "interval": 2,
                "daysOfWeek": ["MO", "TH"],
                "occurrenceCount": null,
                "endDate": "2026-12-31T23:00:00Z",
            }),
        );
    }

    #[test]
    fn recurrence_rule_without_an_interval_repeats_every_period() {
        let rule: RecurrenceRule = serde_json::from_value(serde_json::json!({
            "frequency": "monthly",
            "occurrenceCount": null,
            "endDate": null,
        }))
        .unwrap();
        assert_eq!(rule.interval, 1);
        assert_eq!(rule.frequency, RecurrenceFrequency::Monthly);
        assert!(rule.days_of_week.is_empty());
    }

    #[test]
    fn weekday_code_gives_the_icalendar_code_of_each_day() {
        let days = std::iter::successors(Some(chrono::Weekday::Mon), |day| Some(day.succ()))
            .take(7)
            .map(weekday_code)
            .collect::<Vec<_>>();
        assert_eq!(days, ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]);
    }
}
