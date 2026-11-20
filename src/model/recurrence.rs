use super::instant;
use jiff::{Timestamp, civil::Weekday};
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
    #[serde(default, with = "instant::serde_wire::option")]
    pub end_date: Option<Timestamp>,
}

/// A rule without an interval repeats every period.
const fn one() -> u32 {
    1
}

/// Gives the iCalendar code (`MO` to `SU`) that `RecurrenceRule::days_of_week` holds.
pub const fn weekday_code(day: Weekday) -> &'static str {
    match day {
        Weekday::Monday => "MO",
        Weekday::Tuesday => "TU",
        Weekday::Wednesday => "WE",
        Weekday::Thursday => "TH",
        Weekday::Friday => "FR",
        Weekday::Saturday => "SA",
        Weekday::Sunday => "SU",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::assert_wire_round_trip;
    use crate::test_time::utc;

    #[test]
    fn recurrence_rule_round_trips_with_camel_case_fields() {
        let rule = RecurrenceRule {
            frequency: RecurrenceFrequency::Weekly,
            interval: 2,
            days_of_week: vec!["MO".into(), "TH".into()],
            occurrence_count: None,
            end_date: Some(utc(2026, 12, 31, 23, 0, 0)),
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
        let days = std::iter::successors(Some(Weekday::Monday), |day| Some(day.next()))
            .take(7)
            .map(weekday_code)
            .collect::<Vec<_>>();
        assert_eq!(days, ["MO", "TU", "WE", "TH", "FR", "SA", "SU"]);
    }
}
