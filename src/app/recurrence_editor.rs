//! The recurrence editor of the event form.

use crate::{
    app::ClockZone,
    model::{RecurrenceFrequency, RecurrenceRule, weekday_code},
};
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use std::fmt;

/// The repeat rule of the form: none, one rule that the controls can edit, or rules that
/// stay as they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecurrenceEditorState {
    None,
    Structured(RecurrenceEditorData),
    /// Rules that the controls cannot show. The save sends them back unchanged, so an open and
    /// a save never simplify them.
    Unsupported {
        original_rules: Vec<RecurrenceRule>,
        summary: String,
    },
}

/// One editable rule and the text of its end controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurrenceEditorData {
    pub rule: RecurrenceRule,
    pub end_mode: RecurrenceEndMode,
    pub end_date_buffer: String,
    /// The parsed end date for the summary. Only `to_rule` writes the end into the rule.
    pub validated_end_date: Option<NaiveDate>,
    pub occurrence_count_buffer: String,
    /// The parsed count for the summary. Only `to_rule` writes the end into the rule.
    pub validated_occurrence_count: Option<u32>,
}

/// The end of a rule. `InvalidExisting` is a rule from the helper with both an end date and a
/// count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecurrenceEndMode {
    Never,
    OnDate,
    AfterOccurrences,
    InvalidExisting,
}

/// The reason why the save refuses a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecurrenceValidationError {
    InvalidInterval,
    MissingWeeklyDay,
    InvalidEndDate,
    EndDateBeforeStart,
    InvalidOccurrenceCount,
    InvalidExistingEndCondition,
}

impl fmt::Display for RecurrenceValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::InvalidInterval => "Repeat interval must be at least 1",
            Self::MissingWeeklyDay => "Select at least one weekday for weekly repeats",
            Self::InvalidEndDate => "Repeat end date must use YYYY-MM-DD",
            Self::EndDateBeforeStart => "Repeat end date must be on or after the event start date",
            Self::InvalidOccurrenceCount => "Repeat occurrence count must be a positive integer",
            Self::InvalidExistingEndCondition => {
                "Resolve the existing recurrence end condition before saving"
            }
        })
    }
}

impl RecurrenceEditorData {
    /// Reads the end date in UTC. Rules without an event zone, such as Quick Add rules, use it.
    fn from_rule(rule: RecurrenceRule) -> Self {
        Self::from_rule_in(rule, ClockZone::Named(chrono_tz::UTC))
    }

    /// Reads the end date as a local date in `zone`, the same zone that the save uses.
    fn from_rule_in(rule: RecurrenceRule, zone: ClockZone) -> Self {
        let end_mode = match (&rule.end_date, rule.occurrence_count) {
            (None, None) => RecurrenceEndMode::Never,
            (Some(_), None) => RecurrenceEndMode::OnDate,
            (None, Some(_)) => RecurrenceEndMode::AfterOccurrences,
            (Some(_), Some(_)) => RecurrenceEndMode::InvalidExisting,
        };
        Self {
            end_date_buffer: rule
                .end_date
                .map(|date| date.with_timezone(&zone).format("%Y-%m-%d").to_string())
                .unwrap_or_default(),
            validated_end_date: rule
                .end_date
                .map(|date| date.with_timezone(&zone).date_naive()),
            occurrence_count_buffer: rule
                .occurrence_count
                .map(|value| value.to_string())
                .unwrap_or_default(),
            validated_occurrence_count: rule.occurrence_count.filter(|value| *value > 0),
            rule,
            end_mode,
        }
    }

    /// Converts the editor into a rule. `zone` is the zone of the event: the end date covers
    /// the whole local day in it, so that an occurrence on that day stays.
    pub fn to_rule(
        &self,
        event_start: NaiveDate,
        zone: ClockZone,
    ) -> Result<RecurrenceRule, RecurrenceValidationError> {
        let mut rule = self.rule.clone();
        if rule.interval == 0 {
            return Err(RecurrenceValidationError::InvalidInterval);
        }
        if rule.frequency == RecurrenceFrequency::Weekly && rule.days_of_week.is_empty() {
            return Err(RecurrenceValidationError::MissingWeeklyDay);
        }
        match self.end_mode {
            RecurrenceEndMode::Never => {
                rule.end_date = None;
                rule.occurrence_count = None;
            }
            RecurrenceEndMode::OnDate => {
                let date = parse_recurrence_end_date(&self.end_date_buffer)
                    .ok()
                    .ok_or(RecurrenceValidationError::InvalidEndDate)?;
                if date < event_start {
                    return Err(RecurrenceValidationError::EndDateBeforeStart);
                }
                let end_of_day = date
                    .and_hms_opt(23, 59, 59)
                    .ok_or(RecurrenceValidationError::InvalidEndDate)?;
                let end = zone
                    .from_local_datetime(&end_of_day)
                    .latest()
                    .ok_or(RecurrenceValidationError::InvalidEndDate)?;
                rule.end_date = Some(end.with_timezone(&Utc));
                rule.occurrence_count = None;
            }
            RecurrenceEndMode::AfterOccurrences => {
                let count = self
                    .occurrence_count_buffer
                    .parse::<u32>()
                    .ok()
                    .filter(|value| *value > 0)
                    .ok_or(RecurrenceValidationError::InvalidOccurrenceCount)?;
                rule.occurrence_count = Some(count);
                rule.end_date = None;
            }
            RecurrenceEndMode::InvalidExisting => {
                return Err(RecurrenceValidationError::InvalidExistingEndCondition);
            }
        }
        Ok(rule)
    }

    /// Moves to the next end mode. The rule and both texts stay, so a switch back keeps the
    /// typed input.
    pub(super) fn cycle_end_mode(&mut self, direction: i32) {
        let modes = [
            RecurrenceEndMode::Never,
            RecurrenceEndMode::OnDate,
            RecurrenceEndMode::AfterOccurrences,
        ];
        let current = match self.end_mode {
            RecurrenceEndMode::Never => 0,
            RecurrenceEndMode::OnDate => 1,
            RecurrenceEndMode::AfterOccurrences => 2,
            // The first arrow key resolves an invalid end. The load never picks a mode itself.
            RecurrenceEndMode::InvalidExisting => {
                if direction < 0 {
                    0
                } else {
                    2
                }
            }
        };
        self.end_mode = modes[(current + direction).rem_euclid(modes.len() as i32) as usize];
    }

    /// Parses the end date text again after an edit.
    pub(super) fn refresh_end_date_validation(&mut self, event_start: NaiveDate) {
        self.validated_end_date = (self.end_mode == RecurrenceEndMode::OnDate)
            .then(|| parse_recurrence_end_date(&self.end_date_buffer).ok())
            .flatten()
            .filter(|date| *date >= event_start);
    }

    /// Parses the count text again after an edit.
    pub(super) fn refresh_occurrence_count_validation(&mut self) {
        self.validated_occurrence_count = (self.end_mode == RecurrenceEndMode::AfterOccurrences)
            .then(|| self.occurrence_count_buffer.trim().parse::<u32>().ok())
            .flatten()
            .filter(|count| *count > 0);
    }
}

/// Parses the end date text of the form.
fn parse_recurrence_end_date(text: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d")
        .ok()
        .ok_or_else(|| "Repeat end date must use YYYY-MM-DD".into())
}

/// One day of the weekday row, in the order Monday to Sunday.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WeekdayCursor {
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl WeekdayCursor {
    /// The days in the order of the weekday row.
    pub const ALL: [Self; 7] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];

    /// Gives the iCalendar code of the day, the form that `RecurrenceRule::days_of_week` holds.
    pub fn code(self) -> &'static str {
        match self {
            Self::Monday => "MO",
            Self::Tuesday => "TU",
            Self::Wednesday => "WE",
            Self::Thursday => "TH",
            Self::Friday => "FR",
            Self::Saturday => "SA",
            Self::Sunday => "SU",
        }
    }

    /// Reads an iCalendar code. An unknown code gives `None`.
    pub(super) fn from_code(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|day| day.code() == value)
    }

    /// Gives the day of a chrono weekday.
    pub(super) fn from_weekday(day: chrono::Weekday) -> Self {
        match day {
            chrono::Weekday::Mon => Self::Monday,
            chrono::Weekday::Tue => Self::Tuesday,
            chrono::Weekday::Wed => Self::Wednesday,
            chrono::Weekday::Thu => Self::Thursday,
            chrono::Weekday::Fri => Self::Friday,
            chrono::Weekday::Sat => Self::Saturday,
            chrono::Weekday::Sun => Self::Sunday,
        }
    }

    /// Moves the cursor by `direction` days and wraps around the week.
    #[must_use]
    pub fn move_by(self, direction: i32) -> Self {
        let index = Self::ALL.iter().position(|day| *day == self).unwrap_or(0);
        Self::ALL[(index as i32 + direction).rem_euclid(7) as usize]
    }
}

impl RecurrenceEditorState {
    /// Gives the state of an event that does not repeat.
    pub fn none() -> Self {
        Self::None
    }

    /// Reads the rules with their end dates in UTC.
    pub fn from_rules(rules: &[RecurrenceRule]) -> Self {
        Self::from_rules_in(rules, ClockZone::Named(chrono_tz::UTC))
    }

    /// Reads the rules with their end dates as local dates in the zone of the event.
    pub fn from_rules_in(rules: &[RecurrenceRule], zone: ClockZone) -> Self {
        match rules {
            [] => Self::None,
            [rule]
                if rule.interval > 0
                    && (rule.frequency != RecurrenceFrequency::Weekly
                        || !rule.days_of_week.is_empty()) =>
            {
                Self::Structured(RecurrenceEditorData::from_rule_in(rule.clone(), zone))
            }
            _ => Self::Unsupported {
                original_rules: rules.to_vec(),
                summary: humanize_recurrence(rules),
            },
        }
    }

    /// Gives the rules of the save. Unsupported rules go back unchanged.
    pub fn to_rules(
        &self,
        event_start: NaiveDate,
        zone: ClockZone,
    ) -> Result<Vec<RecurrenceRule>, RecurrenceValidationError> {
        match self {
            Self::None => Ok(vec![]),
            Self::Structured(data) => Ok(vec![data.to_rule(event_start, zone)?]),
            Self::Unsupported { original_rules, .. } => Ok(original_rules.clone()),
        }
    }

    /// Gives the sentence that describes the rule and its end.
    pub fn summary(&self) -> String {
        match self {
            Self::None => "Does not repeat".into(),
            Self::Structured(data) => {
                let summary = humanize_recurrence(std::slice::from_ref(&data.rule));
                match (
                    data.end_mode,
                    data.validated_end_date,
                    data.validated_occurrence_count,
                ) {
                    (RecurrenceEndMode::OnDate, Some(date), _) => {
                        format!("{summary} Until {}", date.format("%-d %b %Y"))
                    }
                    (RecurrenceEndMode::AfterOccurrences, _, Some(count)) => {
                        format!("{summary} For {count} occurrences")
                    }
                    _ => summary,
                }
            }
            Self::Unsupported { summary, .. } => format!("Custom / unsupported: {summary}"),
        }
    }

    /// Gives the value of the repeat row.
    pub fn picker_label(&self) -> &'static str {
        match self {
            Self::None => "Never",
            Self::Structured(data) => match data.rule.frequency {
                RecurrenceFrequency::Daily => "Daily",
                RecurrenceFrequency::Weekly => "Weekly",
                RecurrenceFrequency::Monthly => "Monthly",
                RecurrenceFrequency::Yearly => "Yearly",
            },
            Self::Unsupported { .. } => "Custom / Unsupported recurrence",
        }
    }

    /// Moves to the next repeat preset. A weekly preset repeats on the weekday of `event_date`.
    /// Unsupported rules stay.
    pub(super) fn cycle_mode(&mut self, direction: i32, event_date: NaiveDate) {
        let modes = [
            None,
            Some(RecurrenceFrequency::Daily),
            Some(RecurrenceFrequency::Weekly),
            Some(RecurrenceFrequency::Monthly),
            Some(RecurrenceFrequency::Yearly),
        ];
        let current = match self {
            Self::None => 0,
            Self::Structured(data) => modes
                .iter()
                .position(|mode| *mode == Some(data.rule.frequency))
                .unwrap_or(0),
            Self::Unsupported { .. } => return,
        };
        let next = (current as i32 + direction).rem_euclid(modes.len() as i32) as usize;
        *self = match modes[next] {
            None => Self::None,
            Some(frequency) => Self::Structured(RecurrenceEditorData::from_rule(RecurrenceRule {
                frequency,
                interval: 1,
                days_of_week: if frequency == RecurrenceFrequency::Weekly {
                    vec![weekday_code(event_date.weekday()).into()]
                } else {
                    vec![]
                },
                occurrence_count: None,
                end_date: None,
            })),
        };
    }
}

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

#[cfg(test)]
mod tests;
