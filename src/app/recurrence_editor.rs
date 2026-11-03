//! The recurrence editor of the event form.

use crate::{
    app::ClockZone,
    model::{RecurrenceFrequency, RecurrenceRule, weekday_code},
};
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecurrenceEditorState {
    None,
    Structured(RecurrenceEditorData),
    /// The exact provider-neutral payload is retained so opening and saving an
    /// event cannot silently simplify a rule the structured controls do not
    /// yet understand.
    Unsupported {
        original_rules: Vec<RecurrenceRule>,
        summary: String,
    },
}

/// Owns provider-neutral recurrence data plus future editor-only state.  UI
/// code should use the accessors below rather than depending on the payload.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurrenceEditorData {
    pub rule: RecurrenceRule,
    pub end_mode: RecurrenceEndMode,
    pub end_date_buffer: String,
    /// Parsed editor state only. The provider-neutral rule is not changed
    /// until the existing save conversion is invoked.
    pub validated_end_date: Option<NaiveDate>,
    pub occurrence_count_buffer: String,
    /// Parsed editor state only; see `validated_end_date` above.
    pub validated_occurrence_count: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecurrenceEndMode {
    Never,
    OnDate,
    AfterOccurrences,
    InvalidExisting,
}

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

    /// Changes only editor state. The provider rule and the two input buffers
    /// are retained until the end-value editing and conversion workflow is
    /// introduced, so switching modes cannot discard in-progress input.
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
            // Choosing a direction is an explicit resolution of the invalid
            // existing condition; it never silently picks a mode on load.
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

    pub(super) fn refresh_end_date_validation(&mut self, event_start: NaiveDate) {
        self.validated_end_date = (self.end_mode == RecurrenceEndMode::OnDate)
            .then(|| parse_recurrence_end_date(&self.end_date_buffer).ok())
            .flatten()
            .filter(|date| *date >= event_start);
    }

    pub(super) fn refresh_occurrence_count_validation(&mut self) {
        self.validated_occurrence_count = (self.end_mode == RecurrenceEndMode::AfterOccurrences)
            .then(|| self.occurrence_count_buffer.trim().parse::<u32>().ok())
            .flatten()
            .filter(|count| *count > 0);
    }
}

fn parse_recurrence_end_date(text: &str) -> Result<NaiveDate, String> {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d")
        .ok()
        .ok_or_else(|| "Repeat end date must use YYYY-MM-DD".into())
}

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
    pub const ALL: [Self; 7] = [
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];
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
    pub(super) fn from_code(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|day| day.code() == value)
    }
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
    #[must_use]
    pub fn move_by(self, direction: i32) -> Self {
        let index = Self::ALL.iter().position(|day| *day == self).unwrap_or(0);
        Self::ALL[(index as i32 + direction).rem_euclid(7) as usize]
    }
}

impl RecurrenceEditorState {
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
    pub(super) fn cycle_mode(&mut self, direction: i32, event_date: NaiveDate) {
        if matches!(self, Self::Unsupported { .. }) {
            return;
        }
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
        .filter(|s| !s.is_empty())
        .map(|s| s.parse::<u32>())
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
                .filter(|s| !s.is_empty())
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
mod tests {
    use super::*;
    use crate::app::Clock;
    use crate::{
        app::{
            App, Modal,
            event_form::{EventForm, FormField},
        },
        config::Config,
        model::{CalendarInfo, CalendarPermissions, Snapshot},
    };
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    /// The zone of the rule tests that need no local day.
    const UTC_ZONE: ClockZone = ClockZone::Named(chrono_tz::UTC);

    #[test]
    fn parses_native_recurrence_description() {
        let rule = parse_recurrence("weekly:2:TU,TH").unwrap().remove(0);
        assert_eq!(rule.frequency, RecurrenceFrequency::Weekly);
        assert_eq!(rule.interval, 2);
        assert_eq!(rule.days_of_week, ["TU", "TH"]);
    }

    #[test]
    fn weekly_mode_selects_the_weekday_of_the_event() {
        let mut state = RecurrenceEditorState::None;
        // 2026-10-14 is a Wednesday. None -> Daily -> Weekly.
        let wednesday = NaiveDate::from_ymd_opt(2026, 10, 14).unwrap();
        state.cycle_mode(1, wednesday);
        state.cycle_mode(1, wednesday);
        let RecurrenceEditorState::Structured(data) = state else {
            panic!("weekly mode is structured");
        };
        assert_eq!(data.rule.frequency, RecurrenceFrequency::Weekly);
        assert_eq!(data.rule.days_of_week, vec!["WE".to_owned()]);
    }

    #[test]
    fn describes_weekly_recurrence_for_details() {
        let rule = parse_recurrence("weekly:2:TU,TH").unwrap();
        assert_eq!(
            humanize_recurrence(&rule),
            "Repeats every 2 weeks on Tuesday, Thursday"
        );
    }

    #[test]
    fn recurrence_end_fields_follow_structured_state_and_keep_cursor_valid() {
        let calendars = vec![CalendarInfo {
            id: "work".into(),
            source_id: "mock-work".into(),
            permissions: CalendarPermissions::default(),
            title: "Work".into(),
            account: String::new(),
            provider: String::new(),
            color: "#336699".into(),
            is_writable: true,
            enabled: true,
        }];
        let mut form = EventForm::new(
            0,
            &calendars,
            Clock::System.today(),
            9 * 60,
            60,
            Clock::System,
        );
        let rule = RecurrenceRule {
            frequency: RecurrenceFrequency::Weekly,
            interval: 1,
            days_of_week: vec!["MO".into()],
            occurrence_count: None,
            end_date: None,
        };
        form.recurrence = RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(rule));

        let fields = form.visible_fields();
        assert!(fields.contains(&FormField::Weekdays));
        assert!(fields.contains(&FormField::RecurrenceEnds));
        assert!(!fields.contains(&FormField::RecurrenceEndDate));
        assert!(!fields.contains(&FormField::RecurrenceOccurrences));

        let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
            unreachable!();
        };
        data.end_mode = RecurrenceEndMode::OnDate;
        let fields = form.visible_fields();
        assert!(fields.contains(&FormField::Weekdays));
        assert!(fields.contains(&FormField::RecurrenceEndDate));
        assert!(!fields.contains(&FormField::RecurrenceOccurrences));
        form.selected = fields
            .iter()
            .position(|field| *field == FormField::RecurrenceEndDate)
            .unwrap();

        let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
            unreachable!();
        };
        data.end_mode = RecurrenceEndMode::Never;
        form.normalize_cursor();
        let fields = form.visible_fields();
        assert!(form.selected < fields.len());
        assert_ne!(form.field(), FormField::RecurrenceEndDate);

        let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
            unreachable!();
        };
        data.end_mode = RecurrenceEndMode::AfterOccurrences;
        let fields = form.visible_fields();
        assert!(fields.contains(&FormField::RecurrenceOccurrences));
        assert!(!fields.contains(&FormField::RecurrenceEndDate));

        let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
            unreachable!();
        };
        data.end_mode = RecurrenceEndMode::InvalidExisting;
        let fields = form.visible_fields();
        assert!(fields.contains(&FormField::RecurrenceEnds));
        assert!(!fields.contains(&FormField::RecurrenceEndDate));
        assert!(!fields.contains(&FormField::RecurrenceOccurrences));

        form.recurrence = RecurrenceEditorState::Unsupported {
            original_rules: Vec::new(),
            summary: "Custom recurrence".into(),
        };
        let fields = form.visible_fields();
        assert!(!fields.contains(&FormField::RecurrenceEnds));
        assert!(!fields.contains(&FormField::RecurrenceEndDate));
        assert!(!fields.contains(&FormField::RecurrenceOccurrences));
    }

    #[test]
    fn recurrence_end_mode_cycles_without_mutating_the_rule_or_buffers() {
        let rule = RecurrenceRule {
            frequency: RecurrenceFrequency::Daily,
            interval: 1,
            days_of_week: vec![],
            occurrence_count: None,
            end_date: None,
        };
        let mut data = RecurrenceEditorData::from_rule(rule);
        data.end_date_buffer = "2030-01-31".into();
        data.occurrence_count_buffer = "12".into();

        data.cycle_end_mode(1);
        assert_eq!(data.end_mode, RecurrenceEndMode::OnDate);
        data.cycle_end_mode(1);
        assert_eq!(data.end_mode, RecurrenceEndMode::AfterOccurrences);
        data.cycle_end_mode(1);
        assert_eq!(data.end_mode, RecurrenceEndMode::Never);
        assert_eq!(data.end_date_buffer, "2030-01-31");
        assert_eq!(data.occurrence_count_buffer, "12");
        assert_eq!(data.rule.end_date, None);
        assert_eq!(data.rule.occurrence_count, None);

        data.end_mode = RecurrenceEndMode::InvalidExisting;
        data.cycle_end_mode(1);
        assert_eq!(data.end_mode, RecurrenceEndMode::Never);
        data.end_mode = RecurrenceEndMode::InvalidExisting;
        data.cycle_end_mode(-1);
        assert_eq!(data.end_mode, RecurrenceEndMode::AfterOccurrences);
    }

    #[test]
    fn changing_ends_marks_the_form_dirty_but_navigation_does_not() {
        let calendar = CalendarInfo {
            id: "work".into(),
            source_id: "mock-work".into(),
            permissions: CalendarPermissions::default(),
            title: "Work".into(),
            account: String::new(),
            provider: String::new(),
            color: "#336699".into(),
            is_writable: true,
            enabled: true,
        };
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars: vec![calendar],
                ..Snapshot::default()
            },
        );
        let mut form = EventForm::new(
            0,
            &app.snapshot.calendars,
            app.active_date,
            9 * 60,
            60,
            app.clock,
        );
        form.recurrence =
            RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(RecurrenceRule {
                frequency: RecurrenceFrequency::Daily,
                interval: 1,
                days_of_week: vec![],
                occurrence_count: None,
                end_date: None,
            }));
        form.selected = form
            .visible_fields()
            .iter()
            .position(|field| *field == FormField::RecurrenceEnds)
            .unwrap();
        app.enter_modal(Modal::Form(Box::new(form)));

        app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        assert!(app.event_form().unwrap().dirty);
        assert!(
            app.event_form()
                .unwrap()
                .visible_fields()
                .contains(&FormField::RecurrenceEndDate)
        );

        app.event_form_mut().unwrap().dirty = false;
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert!(!app.event_form().unwrap().dirty);
        app.handle_key(KeyEvent::new(KeyCode::Char('2'), KeyModifiers::NONE));
        assert!(app.event_form().unwrap().dirty);

        app.handle_key(KeyEvent::new(KeyCode::BackTab, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Right, KeyModifiers::NONE));
        app.handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE));
        assert_eq!(
            app.event_form().unwrap().field(),
            FormField::RecurrenceOccurrences
        );
        app.event_form_mut().unwrap().dirty = false;
        app.handle_key(KeyEvent::new(KeyCode::Char('1'), KeyModifiers::NONE));
        assert!(app.event_form().unwrap().dirty);
    }

    #[test]
    fn end_date_buffer_validates_without_mutating_the_recurrence_rule() {
        let calendar = CalendarInfo {
            id: "work".into(),
            source_id: "mock-work".into(),
            permissions: CalendarPermissions::default(),
            title: "Work".into(),
            account: String::new(),
            provider: String::new(),
            color: "#336699".into(),
            is_writable: true,
            enabled: true,
        };
        let mut form = EventForm::new(
            0,
            &[calendar],
            NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            9 * 60,
            60,
            Clock::System,
        );
        form.recurrence =
            RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(RecurrenceRule {
                frequency: RecurrenceFrequency::Daily,
                interval: 1,
                days_of_week: vec![],
                occurrence_count: None,
                end_date: None,
            }));
        let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
            unreachable!();
        };
        data.end_mode = RecurrenceEndMode::OnDate;
        form.selected = form
            .visible_fields()
            .iter()
            .position(|field| *field == FormField::RecurrenceEndDate)
            .unwrap();

        for character in "2026-12-".chars() {
            form.push(character, Clock::System);
        }
        let RecurrenceEditorState::Structured(data) = &form.recurrence else {
            unreachable!();
        };
        assert_eq!(data.end_date_buffer, "2026-12-");
        assert_eq!(data.validated_end_date, None);
        assert_eq!(data.rule.end_date, None);

        for character in "31".chars() {
            form.push(character, Clock::System);
        }
        let RecurrenceEditorState::Structured(data) = &form.recurrence else {
            unreachable!();
        };
        assert_eq!(
            data.validated_end_date,
            Some(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap())
        );
        assert_eq!(data.rule.end_date, None);
        assert_eq!(form.value(&[]), "2026-12-31");
        assert!(form.recurrence.summary().contains("Until 31 Dec 2026"));
    }

    #[test]
    fn invalid_or_early_end_date_stays_buffered_and_is_rejected_on_save() {
        let calendar = CalendarInfo {
            id: "work".into(),
            source_id: "mock-work".into(),
            permissions: CalendarPermissions::default(),
            title: "Work".into(),
            account: String::new(),
            provider: String::new(),
            color: "#336699".into(),
            is_writable: true,
            enabled: true,
        };
        let mut form = EventForm::new(
            0,
            std::slice::from_ref(&calendar),
            NaiveDate::from_ymd_opt(2026, 12, 1).unwrap(),
            9 * 60,
            60,
            Clock::System,
        );
        form.title = "Planning".into();
        form.recurrence =
            RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(RecurrenceRule {
                frequency: RecurrenceFrequency::Daily,
                interval: 1,
                days_of_week: vec![],
                occurrence_count: None,
                end_date: None,
            }));
        let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
            unreachable!();
        };
        data.end_mode = RecurrenceEndMode::OnDate;
        form.selected = form
            .visible_fields()
            .iter()
            .position(|field| *field == FormField::RecurrenceEndDate)
            .unwrap();

        for character in "2026-02-30".chars() {
            form.push(character, Clock::System);
        }
        let RecurrenceEditorState::Structured(data) = &form.recurrence else {
            unreachable!();
        };
        assert_eq!(data.validated_end_date, None);
        assert_eq!(data.end_date_buffer, "2026-02-30");

        for _ in 0..10 {
            form.backspace(Clock::System);
        }
        for character in "2026-11-30".chars() {
            form.push(character, Clock::System);
        }
        let RecurrenceEditorState::Structured(data) = &form.recurrence else {
            unreachable!();
        };
        assert_eq!(data.validated_end_date, None);
        assert_eq!(data.end_date_buffer, "2026-11-30");
        assert!(form.to_draft(&[calendar], Clock::System).is_err());
    }

    #[test]
    fn switching_end_modes_preserves_the_end_date_buffer() {
        let mut data = RecurrenceEditorData::from_rule(RecurrenceRule {
            frequency: RecurrenceFrequency::Daily,
            interval: 1,
            days_of_week: vec![],
            occurrence_count: None,
            end_date: None,
        });
        data.end_mode = RecurrenceEndMode::OnDate;
        data.end_date_buffer = "2026-12-31".into();
        data.refresh_end_date_validation(NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());

        data.cycle_end_mode(1);
        assert_eq!(data.end_mode, RecurrenceEndMode::AfterOccurrences);
        data.cycle_end_mode(1);
        assert_eq!(data.end_mode, RecurrenceEndMode::Never);
        data.cycle_end_mode(1);
        assert_eq!(data.end_mode, RecurrenceEndMode::OnDate);
        assert_eq!(data.end_date_buffer, "2026-12-31");
        assert_eq!(
            data.validated_end_date,
            Some(NaiveDate::from_ymd_opt(2026, 12, 31).unwrap())
        );
    }

    #[test]
    fn occurrence_buffer_validates_without_mutating_the_recurrence_rule() {
        let calendar = CalendarInfo {
            id: "work".into(),
            source_id: "mock-work".into(),
            permissions: CalendarPermissions::default(),
            title: "Work".into(),
            account: String::new(),
            provider: String::new(),
            color: "#336699".into(),
            is_writable: true,
            enabled: true,
        };
        let mut form = EventForm::new(
            0,
            &[calendar],
            Clock::System.today(),
            9 * 60,
            60,
            Clock::System,
        );
        form.recurrence =
            RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(RecurrenceRule {
                frequency: RecurrenceFrequency::Daily,
                interval: 1,
                days_of_week: vec![],
                occurrence_count: None,
                end_date: None,
            }));
        let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
            unreachable!();
        };
        data.end_mode = RecurrenceEndMode::AfterOccurrences;
        form.selected = form
            .visible_fields()
            .iter()
            .position(|field| *field == FormField::RecurrenceOccurrences)
            .unwrap();

        form.push('1', Clock::System);
        let RecurrenceEditorState::Structured(data) = &form.recurrence else {
            unreachable!();
        };
        assert_eq!(data.validated_occurrence_count, Some(1));
        assert_eq!(data.rule.occurrence_count, None);

        form.push('0', Clock::System);
        let RecurrenceEditorState::Structured(data) = &form.recurrence else {
            unreachable!();
        };
        assert_eq!(data.occurrence_count_buffer, "10");
        assert_eq!(data.validated_occurrence_count, Some(10));
        assert_eq!(data.rule.occurrence_count, None);
        assert_eq!(form.value(&[]), "10");
        assert!(form.recurrence.summary().contains("For 10 occurrences"));
    }

    #[test]
    fn invalid_occurrence_counts_stay_buffered_and_are_rejected_on_save() {
        let calendar = CalendarInfo {
            id: "work".into(),
            source_id: "mock-work".into(),
            permissions: CalendarPermissions::default(),
            title: "Work".into(),
            account: String::new(),
            provider: String::new(),
            color: "#336699".into(),
            is_writable: true,
            enabled: true,
        };
        for value in ["", "0", "-1", "abc"] {
            let mut form = EventForm::new(
                0,
                std::slice::from_ref(&calendar),
                Clock::System.today(),
                9 * 60,
                60,
                Clock::System,
            );
            form.title = "Planning".into();
            form.recurrence = RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(
                RecurrenceRule {
                    frequency: RecurrenceFrequency::Daily,
                    interval: 1,
                    days_of_week: vec![],
                    occurrence_count: None,
                    end_date: None,
                },
            ));
            let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
                unreachable!();
            };
            data.end_mode = RecurrenceEndMode::AfterOccurrences;
            form.selected = form
                .visible_fields()
                .iter()
                .position(|field| *field == FormField::RecurrenceOccurrences)
                .unwrap();
            for character in value.chars() {
                form.push(character, Clock::System);
            }
            let RecurrenceEditorState::Structured(data) = &form.recurrence else {
                unreachable!();
            };
            assert_eq!(data.occurrence_count_buffer, value);
            assert_eq!(data.validated_occurrence_count, None);
            assert!(
                form.to_draft(std::slice::from_ref(&calendar), Clock::System)
                    .is_err()
            );
        }
    }

    #[test]
    fn switching_end_modes_preserves_the_occurrence_buffer() {
        let mut data = RecurrenceEditorData::from_rule(RecurrenceRule {
            frequency: RecurrenceFrequency::Weekly,
            interval: 2,
            days_of_week: vec!["MO".into()],
            occurrence_count: None,
            end_date: None,
        });
        data.end_mode = RecurrenceEndMode::AfterOccurrences;
        data.occurrence_count_buffer = "5".into();
        data.refresh_occurrence_count_validation();

        data.cycle_end_mode(-1);
        assert_eq!(data.end_mode, RecurrenceEndMode::OnDate);
        data.cycle_end_mode(1);
        assert_eq!(data.end_mode, RecurrenceEndMode::AfterOccurrences);
        assert_eq!(data.occurrence_count_buffer, "5");
        assert_eq!(data.validated_occurrence_count, Some(5));
    }

    #[test]
    fn recurrence_save_conversion_materializes_each_end_condition() {
        let start = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let base = RecurrenceRule {
            frequency: RecurrenceFrequency::Weekly,
            interval: 2,
            days_of_week: vec!["MO".into(), "WE".into()],
            occurrence_count: None,
            end_date: None,
        };

        let data = RecurrenceEditorData::from_rule(base.clone());
        assert_eq!(data.to_rule(start, UTC_ZONE).unwrap(), base);

        let mut until = RecurrenceEditorData::from_rule(base.clone());
        until.end_mode = RecurrenceEndMode::OnDate;
        until.end_date_buffer = "2026-12-31".into();
        let rule = until.to_rule(start, UTC_ZONE).unwrap();
        assert_eq!(rule.interval, 2);
        assert_eq!(rule.days_of_week, ["MO", "WE"]);
        assert_eq!(rule.occurrence_count, None);
        assert_eq!(
            rule.end_date.unwrap().date_naive(),
            NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()
        );

        let mut count = RecurrenceEditorData::from_rule(base);
        count.end_mode = RecurrenceEndMode::AfterOccurrences;
        count.occurrence_count_buffer = "10".into();
        let rule = count.to_rule(start, UTC_ZONE).unwrap();
        assert_eq!(rule.occurrence_count, Some(10));
        assert_eq!(rule.end_date, None);
    }

    #[test]
    fn recurrence_save_conversion_rejects_invalid_buffers_and_existing_conflicts() {
        let start = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let base = RecurrenceRule {
            frequency: RecurrenceFrequency::Daily,
            interval: 1,
            days_of_week: vec![],
            occurrence_count: None,
            end_date: None,
        };
        let mut date = RecurrenceEditorData::from_rule(base.clone());
        date.end_mode = RecurrenceEndMode::OnDate;
        for buffer in ["", "2026-", "2026-02-30"] {
            date.end_date_buffer = buffer.into();
            assert_eq!(
                date.to_rule(start, UTC_ZONE),
                Err(RecurrenceValidationError::InvalidEndDate)
            );
        }
        date.end_date_buffer = "2026-11-30".into();
        assert_eq!(
            date.to_rule(start, UTC_ZONE),
            Err(RecurrenceValidationError::EndDateBeforeStart)
        );

        let mut count = RecurrenceEditorData::from_rule(base.clone());
        count.end_mode = RecurrenceEndMode::AfterOccurrences;
        for buffer in ["", "0", "abc"] {
            count.occurrence_count_buffer = buffer.into();
            assert_eq!(
                count.to_rule(start, UTC_ZONE),
                Err(RecurrenceValidationError::InvalidOccurrenceCount)
            );
        }
        let mut invalid_existing = RecurrenceEditorData::from_rule(base);
        invalid_existing.end_mode = RecurrenceEndMode::InvalidExisting;
        assert_eq!(
            invalid_existing.to_rule(start, UTC_ZONE),
            Err(RecurrenceValidationError::InvalidExistingEndCondition)
        );
    }

    #[test]
    fn recurrence_state_preserves_existing_and_unsupported_rules_on_save() {
        let start = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
        let existing = RecurrenceRule {
            frequency: RecurrenceFrequency::Weekly,
            interval: 2,
            days_of_week: vec!["MO".into(), "WE".into()],
            occurrence_count: Some(5),
            end_date: None,
        };
        let state = RecurrenceEditorState::from_rules(std::slice::from_ref(&existing));
        assert_eq!(
            state.to_rules(start, UTC_ZONE).unwrap(),
            vec![existing.clone()]
        );

        let unsupported = vec![existing.clone(), existing];
        let state = RecurrenceEditorState::from_rules(&unsupported);
        assert_eq!(state.to_rules(start, UTC_ZONE).unwrap(), unsupported);
    }

    /// Saves a weekly 09:00 form that repeats until `until` and gives its rule.
    fn saved_until_rule(zone: chrono_tz::Tz, until: &str) -> RecurrenceRule {
        let calendar = CalendarInfo {
            id: "work".into(),
            source_id: "mock-work".into(),
            permissions: CalendarPermissions::default(),
            title: "Work".into(),
            account: String::new(),
            provider: String::new(),
            color: "#336699".into(),
            is_writable: true,
            enabled: true,
        };
        let clock = Clock::Fixed(zone.with_ymd_and_hms(2026, 11, 3, 8, 0, 0).unwrap());
        let date = NaiveDate::from_ymd_opt(2026, 11, 3).unwrap();
        let mut form = EventForm::new(0, std::slice::from_ref(&calendar), date, 9 * 60, 60, clock);
        form.title = "Planning".into();
        form.time_zone = zone.name().into();
        form.recurrence =
            RecurrenceEditorState::Structured(RecurrenceEditorData::from_rule(RecurrenceRule {
                frequency: RecurrenceFrequency::Daily,
                interval: 1,
                days_of_week: vec![],
                occurrence_count: None,
                end_date: None,
            }));
        let RecurrenceEditorState::Structured(data) = &mut form.recurrence else {
            unreachable!();
        };
        data.end_mode = RecurrenceEndMode::OnDate;
        data.end_date_buffer = until.into();
        let (draft, _, _) = form
            .to_draft(std::slice::from_ref(&calendar), clock)
            .unwrap();
        draft.recurrence[0].clone()
    }

    #[test]
    fn an_until_date_keeps_the_occurrence_on_that_local_day() {
        let berlin = chrono_tz::Europe::Berlin;
        let rule = saved_until_rule(berlin, "2026-11-10");
        let last_occurrence = berlin.with_ymd_and_hms(2026, 11, 10, 9, 0, 0).unwrap();
        assert!(rule.end_date.unwrap() >= last_occurrence);
        let next_day = berlin.with_ymd_and_hms(2026, 11, 11, 0, 0, 0).unwrap();
        assert!(rule.end_date.unwrap() < next_day);

        // A zone west of UTC reads the same date back, so that a second save keeps the end.
        let los_angeles = chrono_tz::America::Los_Angeles;
        let rule = saved_until_rule(los_angeles, "2026-11-10");
        let event: crate::model::Event = serde_json::from_value(serde_json::json!({
            "id": "repeating",
            "calendarId": "work",
            "title": "Planning",
            "start": "2026-11-03T17:00:00Z",
            "end": "2026-11-03T18:00:00Z",
            "timeZone": "America/Los_Angeles",
            "hasRecurrence": true,
            "recurrence": [rule],
        }))
        .unwrap();
        let clock = Clock::Fixed(los_angeles.with_ymd_and_hms(2026, 11, 3, 8, 0, 0).unwrap());
        let form = EventForm::from_event(&event, &[], clock);
        let RecurrenceEditorState::Structured(data) = &form.recurrence else {
            panic!("a daily rule must open in the structured editor");
        };
        assert_eq!(data.end_date_buffer, "2026-11-10");
    }
}
