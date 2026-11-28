//! The recurrence editor of the event form.

mod syntax;

pub use syntax::humanize_recurrence;

use crate::model::{RecurrenceFrequency, RecurrenceRule, local_time, weekday_code};
use jiff::{
    civil::{Date, Weekday},
    tz::TimeZone,
};
use std::fmt;
use tuilibr::text_field::TextField;

/// The repeat rule of the form: none, one rule for the controls, or rules that stay as they
/// are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecurrenceEditorState {
    /// The event does not repeat.
    None,
    /// The event repeats by one rule that the controls edit.
    Structured(RecurrenceEditorData),
    /// Rules that the controls cannot show. The save sends them back unchanged, so an open and
    /// a save never simplify them.
    Unsupported {
        /// The rules as the helper sent them.
        original_rules: Vec<RecurrenceRule>,
        /// The text that tells the user about the rules.
        summary: String,
    },
}

/// One editable rule and the text of its end controls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurrenceEditorData {
    /// The rule that the controls edit.
    pub rule: RecurrenceRule,
    /// How the rule ends.
    pub end_mode: RecurrenceEndMode,
    /// The text of the end date field.
    pub end_date_buffer: TextField,
    /// The parsed end date for the summary. Only `to_rule` writes the end into the rule.
    pub validated_end_date: Option<Date>,
    /// The text of the occurrence count field.
    pub occurrence_count_buffer: TextField,
    /// The parsed count for the summary. Only `to_rule` writes the end into the rule.
    pub validated_occurrence_count: Option<u32>,
}

/// The end of a rule. `InvalidExisting` is a rule from the helper with both an end date and a
/// count.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecurrenceEndMode {
    /// The rule repeats without an end.
    Never,
    /// The rule ends after the date in the end date field.
    OnDate,
    /// The rule ends after the count in the occurrence count field.
    AfterOccurrences,
    /// The helper sent both an end date and a count.
    InvalidExisting,
}

/// The reason why the save refuses a rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecurrenceValidationError {
    /// The interval is smaller than 1.
    InvalidInterval,
    /// A weekly rule has no weekday.
    MissingWeeklyDay,
    /// The end date text does not use the `YYYY-MM-DD` format.
    InvalidEndDate,
    /// The end date is before the start date of the event.
    EndDateBeforeStart,
    /// The occurrence count is not a positive integer.
    InvalidOccurrenceCount,
    /// The rule from the helper has both an end date and a count.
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
    /// Reads the end date in UTC. Rules without an event zone use it.
    fn from_rule(rule: RecurrenceRule) -> Self {
        Self::from_rule_in(rule, &TimeZone::UTC)
    }

    /// Reads the end date as a local date in `zone`, the same zone that the save uses.
    fn from_rule_in(rule: RecurrenceRule, zone: &TimeZone) -> Self {
        let end_mode = match (&rule.end_date, rule.occurrence_count) {
            (None, None) => RecurrenceEndMode::Never,
            (Some(_), None) => RecurrenceEndMode::OnDate,
            (None, Some(_)) => RecurrenceEndMode::AfterOccurrences,
            (Some(_), Some(_)) => RecurrenceEndMode::InvalidExisting,
        };
        Self {
            end_date_buffer: rule
                .end_date
                .map_or_default(|date| {
                    date.to_zoned_datetime(zone.clone())
                        .strftime("%Y-%m-%d")
                        .to_string()
                })
                .into(),
            validated_end_date: rule
                .end_date
                .map(|date| date.to_zoned_datetime(zone.clone()).date()),
            occurrence_count_buffer: rule
                .occurrence_count
                .map_or_default(|value| value.to_string())
                .into(),
            validated_occurrence_count: rule.occurrence_count.filter(|value| *value > 0),
            rule,
            end_mode,
        }
    }

    /// Converts the editor into a rule. `zone` is the zone of the event. The end date covers
    /// the whole local day in that zone, so that an occurrence on that day stays.
    pub fn to_rule(
        &self,
        event_start: Date,
        zone: &TimeZone,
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
                let date = parse_recurrence_end_date(self.end_date_buffer.text())
                    .ok()
                    .ok_or(RecurrenceValidationError::InvalidEndDate)?;
                if date < event_start {
                    return Err(RecurrenceValidationError::EndDateBeforeStart);
                }
                // An unchanged end date keeps its instant, so that the helper keeps the rule.
                let kept = rule
                    .end_date
                    .filter(|end| end.to_zoned_datetime(zone.clone()).date() == date);
                let end = match kept {
                    Some(end) => end,
                    None => local_time::resolve(zone, date.at(23, 59, 59, 0))
                        .latest()
                        .ok_or(RecurrenceValidationError::InvalidEndDate)?
                        .timestamp(),
                };
                rule.end_date = Some(end);
                rule.occurrence_count = None;
            }
            RecurrenceEndMode::AfterOccurrences => {
                let count = self
                    .occurrence_count_buffer
                    .text()
                    .trim()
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
        self.end_mode = modes[wrapped_index(current, direction, modes.len())];
    }

    /// Parses the end date text again after an edit.
    pub(super) fn refresh_end_date_validation(&mut self, event_start: Date) {
        self.validated_end_date = (self.end_mode == RecurrenceEndMode::OnDate)
            .then(|| parse_recurrence_end_date(self.end_date_buffer.text()).ok())
            .flatten()
            .filter(|date| *date >= event_start);
    }

    /// Parses the count text again after an edit.
    pub(super) fn refresh_occurrence_count_validation(&mut self) {
        self.validated_occurrence_count = (self.end_mode == RecurrenceEndMode::AfterOccurrences)
            .then(|| {
                self.occurrence_count_buffer
                    .text()
                    .trim()
                    .parse::<u32>()
                    .ok()
            })
            .flatten()
            .filter(|count| *count > 0);
    }
}

/// Gives the index `direction` steps away from `index` in a list of `len` items, so that a
/// cycle wraps around at both ends.
fn wrapped_index(index: usize, direction: i32, len: usize) -> usize {
    let len = i64::try_from(len).unwrap_or(i64::MAX).max(1);
    let index = i64::try_from(index).unwrap_or_default();
    usize::try_from((index + i64::from(direction)).rem_euclid(len)).unwrap_or_default()
}

/// Parses the end date text of the form.
fn parse_recurrence_end_date(text: &str) -> Result<Date, String> {
    Date::strptime("%Y-%m-%d", text.trim())
        .ok()
        .ok_or_else(|| "Repeat end date must use YYYY-MM-DD".into())
}

/// One day of the weekday row, in the order Monday to Sunday.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum WeekdayCursor {
    /// Monday.
    Monday,
    /// Tuesday.
    Tuesday,
    /// Wednesday.
    Wednesday,
    /// Thursday.
    Thursday,
    /// Friday.
    Friday,
    /// Saturday.
    Saturday,
    /// Sunday.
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
    pub const fn code(self) -> &'static str {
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

    /// Gives the day of a weekday.
    pub(super) const fn from_weekday(day: Weekday) -> Self {
        match day {
            Weekday::Monday => Self::Monday,
            Weekday::Tuesday => Self::Tuesday,
            Weekday::Wednesday => Self::Wednesday,
            Weekday::Thursday => Self::Thursday,
            Weekday::Friday => Self::Friday,
            Weekday::Saturday => Self::Saturday,
            Weekday::Sunday => Self::Sunday,
        }
    }

    /// Moves the cursor by `direction` days and wraps around the week.
    #[must_use]
    pub fn move_by(self, direction: i32) -> Self {
        let index = Self::ALL.iter().position(|day| *day == self).unwrap_or(0);
        Self::ALL[wrapped_index(index, direction, Self::ALL.len())]
    }
}

impl RecurrenceEditorState {
    /// Gives the state of an event that does not repeat.
    pub const fn none() -> Self {
        Self::None
    }

    /// Reads the rules with their end dates as local dates in the zone of the event.
    pub fn from_rules_in(rules: &[RecurrenceRule], zone: &TimeZone) -> Self {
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
        event_start: Date,
        zone: &TimeZone,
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
                        format!("{summary} Until {}", date.strftime("%-d %b %Y"))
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
    pub const fn picker_label(&self) -> &'static str {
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
    pub(super) fn cycle_mode(&mut self, direction: i32, event_date: Date) {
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
        let next = wrapped_index(current, direction, modes.len());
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

#[cfg(test)]
mod tests;
