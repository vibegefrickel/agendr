//! The alarm editor of the event form.

use crate::model::{Alarm, AlarmMutation, TimeZoneProvenance};
use chrono::{DateTime, LocalResult, NaiveDate, NaiveTime, TimeZone, Utc};
use chrono_tz::Tz;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlarmEditorState {
    NoAlarms { data: EditableAlarmData },
    EditableBasic { data: EditableAlarmData },
    ProtectedExisting,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditableAlarm {
    /// The signed offset follows `EKAlarm.relativeOffset`: zero is at event
    /// time and negative values are before it.
    Relative { relative_seconds: i64 },
    /// A canonical instant. Future UI work must separately choose how to
    /// collect a wall-clock value and resolve DST; this model never does so.
    Absolute { date_time: DateTime<Utc> },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlarmValidationError {
    InvalidPayload,
    UnsupportedRelativeOffset,
    InvalidDate,
    InvalidTime,
    InvalidTimeZone,
    NonexistentLocalTime,
    AmbiguousLocalTime,
}

impl fmt::Display for AlarmValidationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPayload => write!(f, "Invalid alarm payload"),
            Self::UnsupportedRelativeOffset => {
                write!(f, "Relative alarms must be at or before the event")
            }
            Self::InvalidDate => write!(f, "Date must use YYYY-MM-DD"),
            Self::InvalidTime => write!(f, "Time must use HH:MM"),
            Self::InvalidTimeZone => write!(f, "Event time zone is invalid"),
            Self::NonexistentLocalTime => write!(f, "This local time does not exist"),
            Self::AmbiguousLocalTime => write!(f, "This local time is ambiguous"),
        }
    }
}

impl EditableAlarm {
    fn from_alarm(alarm: &Alarm) -> Result<Self, AlarmValidationError> {
        if !alarm.is_editable {
            return Err(AlarmValidationError::InvalidPayload);
        }
        match (alarm.relative_seconds, alarm.absolute_date) {
            (Some(relative_seconds), None)
                if relative_seconds <= 0 && relative_seconds % 60 == 0 =>
            {
                Ok(Self::Relative { relative_seconds })
            }
            (Some(_), None) => Err(AlarmValidationError::UnsupportedRelativeOffset),
            (None, Some(date_time)) => Ok(Self::Absolute { date_time }),
            _ => Err(AlarmValidationError::InvalidPayload),
        }
    }

    fn to_alarm(&self) -> Result<Alarm, AlarmValidationError> {
        match self {
            Self::Relative { relative_seconds } if *relative_seconds <= 0 => Ok(Alarm {
                relative_seconds: Some(*relative_seconds),
                absolute_date: None,
                is_editable: true,
            }),
            Self::Relative { .. } => Err(AlarmValidationError::UnsupportedRelativeOffset),
            Self::Absolute { date_time } => Ok(Alarm {
                relative_seconds: None,
                absolute_date: Some(*date_time),
                is_editable: true,
            }),
        }
    }

    fn display_in_timezone(&self, time_zone: &str) -> String {
        match self {
            Self::Relative { relative_seconds } => relative_alarm_label(*relative_seconds),
            Self::Absolute { date_time } => format_absolute_alarm(*date_time, time_zone),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditableAlarmData {
    original: Vec<Alarm>,
    alarms: Vec<EditableAlarm>,
    selected: usize,
    interaction: AlarmInteraction,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum AlarmInteraction {
    Browse,
    Preset {
        selected: usize,
    },
    Custom {
        buffer: String,
    },
    Edit {
        buffer: String,
    },
    AbsoluteEdit {
        date_buffer: String,
        time_buffer: String,
        field: AbsoluteAlarmField,
    },
    AbsoluteAmbiguous {
        first: DateTime<Utc>,
        second: DateTime<Utc>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AbsoluteAlarmField {
    Date,
    Time,
}

const ALARM_PRESETS: [Option<i64>; 9] = [
    Some(0),
    Some(-5 * 60),
    Some(-10 * 60),
    Some(-15 * 60),
    Some(-30 * 60),
    Some(-60 * 60),
    Some(-2 * 60 * 60),
    Some(-24 * 60 * 60),
    None,
];

const ALARM_PRESET_LABELS: [&str; 9] = [
    "At event time",
    "5 minutes before",
    "10 minutes before",
    "15 minutes before",
    "30 minutes before",
    "1 hour before",
    "2 hours before",
    "1 day before",
    "Custom",
];

impl AlarmEditorState {
    pub(super) fn new_event() -> Self {
        Self::EditableBasic {
            data: EditableAlarmData {
                original: vec![],
                alarms: vec![EditableAlarm::Relative {
                    relative_seconds: -15 * 60,
                }],
                selected: 0,
                interaction: AlarmInteraction::Browse,
            },
        }
    }

    pub(super) fn from_existing(alarms: &[Alarm]) -> Self {
        if alarms.is_empty() {
            Self::NoAlarms {
                data: EditableAlarmData {
                    original: vec![],
                    alarms: vec![],
                    selected: 0,
                    interaction: AlarmInteraction::Browse,
                },
            }
        } else if let Ok(entries) = alarms
            .iter()
            .map(EditableAlarm::from_alarm)
            .collect::<Result<Vec<_>, _>>()
        {
            Self::EditableBasic {
                data: EditableAlarmData {
                    original: alarms.to_vec(),
                    alarms: entries,
                    selected: 0,
                    interaction: AlarmInteraction::Browse,
                },
            }
        } else {
            Self::ProtectedExisting
        }
    }

    pub(super) fn from_event_alarms(
        alarms: &[Alarm],
        all_day: bool,
        provenance: TimeZoneProvenance,
    ) -> Self {
        if all_day
            && (alarms.iter().any(|alarm| alarm.relative_seconds.is_some())
                || (alarms.iter().any(|alarm| alarm.absolute_date.is_some())
                    && provenance != TimeZoneProvenance::ExplicitEvent))
        {
            Self::ProtectedExisting
        } else {
            Self::from_existing(alarms)
        }
    }

    pub(super) fn display_in_timezone(&self, time_zone: &str) -> String {
        match self {
            Self::NoAlarms { data } | Self::EditableBasic { data } => data.display(time_zone),
            Self::ProtectedExisting => "Custom / protected alarm".into(),
        }
    }

    /// Keeps `handle_key` short; the alarm list is the one state that owns `a`, `d` and Enter.
    fn handle_browse_key(
        data: &mut EditableAlarmData,
        key: KeyEvent,
        time_zone: &str,
    ) -> Option<Result<bool, String>> {
        match key.code {
            KeyCode::Char('a') => {
                data.interaction = AlarmInteraction::Preset { selected: 0 };
                Some(Ok(false))
            }
            KeyCode::Char('d') if !data.alarms.is_empty() => {
                data.alarms.remove(data.selected);
                data.selected = data.selected.min(data.alarms.len().saturating_sub(1));
                Some(Ok(true))
            }
            KeyCode::Enter if !data.alarms.is_empty() => match data.alarms[data.selected] {
                EditableAlarm::Relative { relative_seconds } => {
                    data.interaction = AlarmInteraction::Edit {
                        buffer: relative_duration_text(relative_seconds),
                    };
                    Some(Ok(false))
                }
                EditableAlarm::Absolute { date_time } => {
                    match absolute_edit_buffers(date_time, time_zone) {
                        Ok((date_buffer, time_buffer)) => {
                            data.interaction = AlarmInteraction::AbsoluteEdit {
                                date_buffer,
                                time_buffer,
                                field: AbsoluteAlarmField::Date,
                            };
                            Some(Ok(false))
                        }
                        Err(error) => Some(Err(error.to_string())),
                    }
                }
            },
            KeyCode::Char('j') | KeyCode::Down if !data.alarms.is_empty() => {
                data.selected = (data.selected + 1) % data.alarms.len();
                Some(Ok(false))
            }
            KeyCode::Char('k') | KeyCode::Up if !data.alarms.is_empty() => {
                data.selected = (data.selected + data.alarms.len() - 1) % data.alarms.len();
                Some(Ok(false))
            }
            _ => None,
        }
    }

    /// Handles only keys that belong to the structured alarm manager. `None`
    /// lets the surrounding form keep its normal navigation and escape rules.
    pub(super) fn handle_key(
        &mut self,
        key: KeyEvent,
        time_zone: &str,
    ) -> Option<Result<bool, String>> {
        let data = match self {
            Self::NoAlarms { data } | Self::EditableBasic { data } => data,
            Self::ProtectedExisting => return None,
        };
        match &mut data.interaction {
            AlarmInteraction::Browse => Self::handle_browse_key(data, key, time_zone),
            AlarmInteraction::Preset { selected } => match key.code {
                KeyCode::Esc => {
                    data.interaction = AlarmInteraction::Browse;
                    Some(Ok(false))
                }
                KeyCode::Char('j') | KeyCode::Down => {
                    *selected = (*selected + 1) % ALARM_PRESETS.len();
                    Some(Ok(false))
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    *selected = (*selected + ALARM_PRESETS.len() - 1) % ALARM_PRESETS.len();
                    Some(Ok(false))
                }
                KeyCode::Enter => {
                    if let Some(relative_seconds) = ALARM_PRESETS[*selected] {
                        data.alarms
                            .push(EditableAlarm::Relative { relative_seconds });
                        data.selected = data.alarms.len() - 1;
                        data.interaction = AlarmInteraction::Browse;
                        Some(Ok(true))
                    } else {
                        data.interaction = AlarmInteraction::Custom {
                            buffer: String::new(),
                        };
                        Some(Ok(false))
                    }
                }
                _ => Some(Ok(false)),
            },
            AlarmInteraction::Custom { buffer } | AlarmInteraction::Edit { buffer } => {
                match key.code {
                    KeyCode::Esc => {
                        data.interaction = AlarmInteraction::Browse;
                        Some(Ok(false))
                    }
                    KeyCode::Backspace => Some(Ok(buffer.pop().is_some())),
                    KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                        buffer.push(character);
                        Some(Ok(true))
                    }
                    KeyCode::Enter => {
                        let relative_seconds = match parse_relative_alarm_duration(buffer) {
                            Ok(seconds) => seconds,
                            Err(error) => return Some(Err(error)),
                        };
                        let editing = matches!(data.interaction, AlarmInteraction::Edit { .. });
                        if editing {
                            data.alarms[data.selected] =
                                EditableAlarm::Relative { relative_seconds };
                        } else {
                            data.alarms
                                .push(EditableAlarm::Relative { relative_seconds });
                            data.selected = data.alarms.len() - 1;
                        }
                        data.interaction = AlarmInteraction::Browse;
                        Some(Ok(true))
                    }
                    _ => Some(Ok(false)),
                }
            }
            AlarmInteraction::AbsoluteEdit {
                date_buffer,
                time_buffer,
                field,
            } => match key.code {
                KeyCode::Esc => {
                    data.interaction = AlarmInteraction::Browse;
                    Some(Ok(false))
                }
                KeyCode::Tab => {
                    *field = match *field {
                        AbsoluteAlarmField::Date => AbsoluteAlarmField::Time,
                        AbsoluteAlarmField::Time => AbsoluteAlarmField::Date,
                    };
                    Some(Ok(false))
                }
                KeyCode::Backspace => Some(Ok(match field {
                    AbsoluteAlarmField::Date => date_buffer.pop().is_some(),
                    AbsoluteAlarmField::Time => time_buffer.pop().is_some(),
                })),
                KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    match field {
                        AbsoluteAlarmField::Date => date_buffer.push(character),
                        AbsoluteAlarmField::Time => time_buffer.push(character),
                    }
                    Some(Ok(true))
                }
                KeyCode::Enter => match resolve_absolute_alarm(date_buffer, time_buffer, time_zone)
                {
                    Ok(AbsoluteResolution::Single(date_time)) => {
                        data.alarms[data.selected] = EditableAlarm::Absolute { date_time };
                        data.interaction = AlarmInteraction::Browse;
                        Some(Ok(true))
                    }
                    Ok(AbsoluteResolution::Ambiguous(first, second)) => {
                        data.interaction = AlarmInteraction::AbsoluteAmbiguous { first, second };
                        Some(Ok(false))
                    }
                    Err(error) => Some(Err(error.to_string())),
                },
                _ => Some(Ok(false)),
            },
            AlarmInteraction::AbsoluteAmbiguous { first, second } => match key.code {
                KeyCode::Esc => {
                    data.interaction = AlarmInteraction::Browse;
                    Some(Ok(false))
                }
                KeyCode::Char('1') => {
                    data.alarms[data.selected] = EditableAlarm::Absolute { date_time: *first };
                    data.interaction = AlarmInteraction::Browse;
                    Some(Ok(true))
                }
                KeyCode::Char('2') => {
                    data.alarms[data.selected] = EditableAlarm::Absolute { date_time: *second };
                    data.interaction = AlarmInteraction::Browse;
                    Some(Ok(true))
                }
                _ => Some(Ok(false)),
            },
        }
    }

    pub(super) fn draft_alarms_and_mutation(
        &self,
        updating: bool,
    ) -> Result<(Vec<Alarm>, AlarmMutation), String> {
        match self {
            Self::ProtectedExisting if updating => Ok((vec![], AlarmMutation::Preserve)),
            Self::ProtectedExisting => Err("Custom / protected alarms cannot be duplicated".into()),
            Self::NoAlarms { data } | Self::EditableBasic { data } => {
                if !matches!(data.interaction, AlarmInteraction::Browse) {
                    return Err("Finish or cancel alarm editing before saving".into());
                }
                let alarms = data.to_alarms().map_err(|error| error.to_string())?;
                validate_replacement_alarms(&alarms)?;
                Ok((
                    alarms.clone(),
                    if updating && alarms == data.original {
                        AlarmMutation::Preserve
                    } else {
                        AlarmMutation::Replace(alarms)
                    },
                ))
            }
        }
    }

    pub(super) fn is_protected(&self) -> bool {
        matches!(self, Self::ProtectedExisting)
    }

    /// Tells whether the list holds a relative alarm. An all-day event cannot keep one, because
    /// its offset counts from midnight.
    pub(super) fn has_relative_alarm(&self) -> bool {
        matches!(self, Self::NoAlarms { data } | Self::EditableBasic { data }
            if data.alarms.iter().any(|alarm| matches!(alarm, EditableAlarm::Relative { .. })))
    }

    pub(super) fn allows_all_day_actions(&self) -> bool {
        matches!(self, Self::EditableBasic { data } if !data.alarms.is_empty() && data.alarms.iter().all(|alarm| matches!(alarm, EditableAlarm::Absolute { .. })))
    }
}

impl EditableAlarmData {
    fn to_alarms(&self) -> Result<Vec<Alarm>, AlarmValidationError> {
        self.alarms.iter().map(EditableAlarm::to_alarm).collect()
    }

    fn display(&self, time_zone: &str) -> String {
        match &self.interaction {
            AlarmInteraction::Browse if self.alarms.is_empty() => "None · a add alarm".into(),
            AlarmInteraction::Browse => self
                .alarms
                .iter()
                .enumerate()
                .map(|(index, alarm)| {
                    format!(
                        "{}{}",
                        if index == self.selected { "> " } else { "" },
                        alarm.display_in_timezone(time_zone)
                    )
                })
                .collect::<Vec<_>>()
                .join(" · "),
            AlarmInteraction::Preset { selected } => format!(
                "Add: {} (j/k choose · Enter select · Esc cancel)",
                ALARM_PRESET_LABELS[*selected]
            ),
            AlarmInteraction::Custom { buffer } => {
                format!("Custom: {buffer} (5m, 2h, 1d · Enter add · Esc cancel)")
            }
            AlarmInteraction::Edit { buffer } => {
                format!("Edit: {buffer} (5m, 2h, 1d · Enter save · Esc cancel)")
            }
            AlarmInteraction::AbsoluteEdit {
                date_buffer,
                time_buffer,
                field,
            } => format!(
                "Absolute {}: {} {} (Tab field · Enter save · Esc cancel)",
                if *field == AbsoluteAlarmField::Date {
                    "date"
                } else {
                    "time"
                },
                date_buffer,
                time_buffer
            ),
            AlarmInteraction::AbsoluteAmbiguous { first, second } => format!(
                "Ambiguous local time: 1 {} · 2 {} · Esc cancel",
                first.format("%z"),
                second.format("%z")
            ),
        }
    }
}

fn parse_relative_alarm_duration(text: &str) -> Result<i64, String> {
    let alarm = parse_alarms(text)?;
    match alarm.as_slice() {
        [
            Alarm {
                relative_seconds: Some(seconds),
                absolute_date: None,
                ..
            },
        ] if *seconds <= 0 => Ok(*seconds),
        _ => Err("Custom alarm must be one relative duration such as 5m, 2h, or 1d".into()),
    }
}

fn relative_duration_text(relative_seconds: i64) -> String {
    let seconds = relative_seconds.unsigned_abs();
    if seconds == 0 {
        "0m".into()
    } else if seconds.is_multiple_of(86_400) {
        format!("{}d", seconds / 86_400)
    } else if seconds.is_multiple_of(3_600) {
        format!("{}h", seconds / 3_600)
    } else {
        format!("{}m", seconds / 60)
    }
}

fn relative_alarm_label(relative_seconds: i64) -> String {
    if relative_seconds == 0 {
        "At event time".into()
    } else {
        let duration = relative_duration_text(relative_seconds);
        format!("{duration} before")
    }
}

/// Absolute alarms stay canonical UTC instants. Event start/end fields are
/// wall-clock strings resolved in the zone of the app clock in `parse_local`; future
/// absolute-alarm controls must explicitly choose a time zone and resolve DST
/// gaps/overlaps before producing this value.
fn format_absolute_alarm(date_time: DateTime<Utc>, time_zone: &str) -> String {
    let rendered = alarm_time_zone(time_zone).map_or_else(
        |_| date_time.format("%-d %b %Y, %H:%M UTC").to_string(),
        |zone| {
            date_time
                .with_timezone(&zone)
                .format("%-d %b %Y, %H:%M")
                .to_string()
        },
    );
    format!("{rendered} (absolute)")
}

#[derive(Debug, PartialEq, Eq)]
enum AbsoluteResolution {
    Single(DateTime<Utc>),
    Ambiguous(DateTime<Utc>, DateTime<Utc>),
}

fn alarm_time_zone(name: &str) -> Result<Tz, AlarmValidationError> {
    name.parse::<Tz>()
        .ok()
        .ok_or(AlarmValidationError::InvalidTimeZone)
}

fn absolute_edit_buffers(
    date_time: DateTime<Utc>,
    time_zone: &str,
) -> Result<(String, String), AlarmValidationError> {
    let zone = alarm_time_zone(time_zone)?;
    let local = date_time.with_timezone(&zone);
    Ok((
        local.format("%Y-%m-%d").to_string(),
        local.format("%H:%M").to_string(),
    ))
}

fn resolve_absolute_alarm(
    date_buffer: &str,
    time_buffer: &str,
    time_zone: &str,
) -> Result<AbsoluteResolution, AlarmValidationError> {
    let date = NaiveDate::parse_from_str(date_buffer.trim(), "%Y-%m-%d")
        .ok()
        .ok_or(AlarmValidationError::InvalidDate)?;
    let time = NaiveTime::parse_from_str(time_buffer.trim(), "%H:%M")
        .ok()
        .ok_or(AlarmValidationError::InvalidTime)?;
    let zone = alarm_time_zone(time_zone)?;
    match zone.from_local_datetime(&date.and_time(time)) {
        LocalResult::Single(value) => Ok(AbsoluteResolution::Single(value.with_timezone(&Utc))),
        LocalResult::None => Err(AlarmValidationError::NonexistentLocalTime),
        LocalResult::Ambiguous(first, second) => Ok(AbsoluteResolution::Ambiguous(
            first.with_timezone(&Utc),
            second.with_timezone(&Utc),
        )),
    }
}

fn validate_replacement_alarms(alarms: &[Alarm]) -> Result<(), String> {
    if alarms.iter().all(|alarm| {
        matches!(
            (alarm.relative_seconds, alarm.absolute_date),
            (Some(_), None) | (None, Some(_))
        )
    }) {
        Ok(())
    } else {
        Err("Invalid alarm payload".into())
    }
}

pub fn parse_alarms(text: &str) -> Result<Vec<Alarm>, String> {
    if text.trim().is_empty() || text.trim().eq_ignore_ascii_case("none") {
        return Ok(vec![]);
    }
    text.split(',')
        .map(|item| {
            let item = item.trim();
            if let Some(date) = item.strip_prefix('@') {
                let absolute = DateTime::parse_from_rfc3339(date)
                    .ok()
                    .ok_or_else(|| format!("Invalid absolute alert: {item}"))?;
                return Ok(Alarm {
                    relative_seconds: None,
                    absolute_date: Some(absolute.with_timezone(&Utc)),
                    is_editable: true,
                });
            }
            let (number, unit) = item.split_at(item.len().saturating_sub(1));
            let amount: i64 = number
                .parse()
                .ok()
                .ok_or_else(|| format!("Invalid alert: {item}"))?;
            if amount < 0 {
                return Err(format!("Alert must be at or before the event: {item}"));
            }
            let multiplier = match unit.to_ascii_lowercase().as_str() {
                "m" => 60,
                "h" => 3600,
                "d" => 86400,
                _ => return Err(format!("Alert unit must be m, h, or d: {item}")),
            };
            let seconds = amount
                .checked_mul(multiplier)
                .ok_or_else(|| format!("Alert is too large: {item}"))?;
            Ok(Alarm {
                relative_seconds: Some(-seconds),
                absolute_date: None,
                is_editable: true,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::test_support::key;

    fn alarm_key(state: &mut AlarmEditorState, key: KeyEvent) -> Result<bool, String> {
        state
            .handle_key(key, "UTC")
            .expect("alarm key should be handled")
    }

    #[test]
    fn parses_relative_and_absolute_alarms() {
        let alarms = parse_alarms("15m, 1d, @2026-09-01T12:00:00Z").unwrap();
        assert_eq!(alarms[0].relative_seconds, Some(-900));
        assert_eq!(alarms[1].relative_seconds, Some(-86400));
        assert!(alarms[2].absolute_date.is_some());
    }

    #[test]
    fn alarm_editor_preserves_unchanged_basic_alarms_and_protects_lossy_forms() {
        let basic = Alarm {
            relative_seconds: Some(-900),
            absolute_date: None,
            is_editable: true,
        };
        let state = AlarmEditorState::from_existing(std::slice::from_ref(&basic));
        assert_eq!(
            state.draft_alarms_and_mutation(true).unwrap().1,
            AlarmMutation::Preserve
        );

        let non_minute = Alarm {
            relative_seconds: Some(-630),
            absolute_date: None,
            is_editable: true,
        };
        let protected = AlarmEditorState::from_existing(&[basic, non_minute]);
        assert!(protected.is_protected());
        assert_eq!(
            protected.draft_alarms_and_mutation(true).unwrap().1,
            AlarmMutation::Preserve
        );

        let absolute = Alarm {
            relative_seconds: None,
            absolute_date: Some(Utc::now()),
            is_editable: true,
        };
        assert!(!AlarmEditorState::from_existing(&[absolute]).is_protected());
    }

    #[test]
    fn all_day_relative_alarms_are_protected_while_explicit_absolute_is_allowed() {
        for seconds in [0, -900, -86_400] {
            assert!(
                AlarmEditorState::from_event_alarms(
                    &[Alarm {
                        relative_seconds: Some(seconds),
                        absolute_date: None,
                        is_editable: true
                    }],
                    true,
                    TimeZoneProvenance::ExplicitEvent,
                )
                .is_protected()
            );
        }
        let absolute = Alarm {
            relative_seconds: None,
            absolute_date: Some(Utc::now()),
            is_editable: true,
        };
        assert!(
            !AlarmEditorState::from_event_alarms(
                std::slice::from_ref(&absolute),
                true,
                TimeZoneProvenance::ExplicitEvent
            )
            .is_protected()
        );
        assert!(
            AlarmEditorState::from_event_alarms(
                &[absolute],
                true,
                TimeZoneProvenance::HelperFallback
            )
            .is_protected()
        );
    }

    #[test]
    fn editable_alarm_round_trips_relative_absolute_and_safe_mixed_collections() {
        let instant = Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap();
        let relative = Alarm {
            relative_seconds: Some(-900),
            absolute_date: None,
            is_editable: true,
        };
        let absolute = Alarm {
            relative_seconds: None,
            absolute_date: Some(instant),
            is_editable: true,
        };
        assert_eq!(
            EditableAlarm::from_alarm(&relative).unwrap(),
            EditableAlarm::Relative {
                relative_seconds: -900
            }
        );
        assert_eq!(
            EditableAlarm::from_alarm(&relative)
                .unwrap()
                .to_alarm()
                .unwrap(),
            relative
        );
        assert_eq!(
            EditableAlarm::from_alarm(&absolute).unwrap(),
            EditableAlarm::Absolute { date_time: instant }
        );
        assert_eq!(
            EditableAlarm::from_alarm(&absolute)
                .unwrap()
                .to_alarm()
                .unwrap(),
            absolute
        );

        let state = AlarmEditorState::from_existing(&[relative.clone(), absolute.clone()]);
        let AlarmEditorState::EditableBasic { data } = &state else {
            panic!("lossless mixed collection must be structurally represented");
        };
        assert_eq!(data.alarms.len(), 2);
        assert_eq!(data.to_alarms().unwrap(), vec![relative, absolute]);
        assert_eq!(
            state.draft_alarms_and_mutation(true).unwrap().1,
            AlarmMutation::Preserve
        );
        assert!(
            state
                .display_in_timezone("UTC")
                .contains("1 Sep 2026, 12:00")
        );
    }

    #[test]
    fn invalid_or_provider_marked_absolute_alarms_remain_protected() {
        let instant = Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap();
        for alarm in [
            Alarm {
                relative_seconds: Some(-900),
                absolute_date: Some(instant),
                is_editable: true,
            },
            Alarm {
                relative_seconds: None,
                absolute_date: None,
                is_editable: true,
            },
            Alarm {
                relative_seconds: None,
                absolute_date: Some(instant),
                is_editable: false,
            },
        ] {
            assert!(AlarmEditorState::from_existing(&[alarm]).is_protected());
        }
    }

    #[test]
    fn changed_absolute_alarm_materializes_replace_without_losing_the_instant() {
        let first = Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap();
        let second = Utc.with_ymd_and_hms(2026, 9, 2, 12, 0, 0).unwrap();
        let original = Alarm {
            relative_seconds: None,
            absolute_date: Some(first),
            is_editable: true,
        };
        let mut state = AlarmEditorState::from_existing(&[original]);
        let AlarmEditorState::EditableBasic { data } = &mut state else {
            panic!("basic absolute alarm should be structurally represented");
        };
        data.alarms[0] = EditableAlarm::Absolute { date_time: second };
        assert_eq!(
            state.draft_alarms_and_mutation(true).unwrap().1,
            AlarmMutation::Replace(vec![Alarm {
                relative_seconds: None,
                absolute_date: Some(second),
                is_editable: true,
            }])
        );
    }

    #[test]
    fn absolute_structural_state_does_not_capture_form_navigation_or_escape() {
        let state = AlarmEditorState::from_existing(&[Alarm {
            relative_seconds: None,
            absolute_date: Some(Utc.with_ymd_and_hms(2026, 9, 1, 12, 0, 0).unwrap()),
            is_editable: true,
        }]);
        let mut state = state;
        assert!(
            state
                .handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), "UTC")
                .is_none()
        );
        assert!(
            state
                .handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), "UTC")
                .is_none()
        );
    }

    #[test]
    fn absolute_alarm_resolution_is_timezone_and_dst_safe() {
        let AbsoluteResolution::Single(instant) =
            resolve_absolute_alarm("2026-09-15", "12:30", "Europe/Berlin").unwrap()
        else {
            panic!("ordinary time must resolve once")
        };
        assert_eq!(
            absolute_edit_buffers(instant, "Europe/Berlin").unwrap(),
            ("2026-09-15".into(), "12:30".into())
        );
        assert_eq!(
            resolve_absolute_alarm("2026-03-29", "02:30", "Europe/Berlin"),
            Err(AlarmValidationError::NonexistentLocalTime)
        );
        let AbsoluteResolution::Ambiguous(first, second) =
            resolve_absolute_alarm("2026-10-25", "02:30", "Europe/Berlin").unwrap()
        else {
            panic!("fall-back time must require a choice")
        };
        assert_ne!(first, second);
    }

    #[test]
    fn alarm_editor_add_edit_delete_and_custom_values_are_structured() {
        let basic = Alarm {
            relative_seconds: Some(-900),
            absolute_date: None,
            is_editable: true,
        };
        let mut state = AlarmEditorState::from_existing(&[basic]);

        // Edit 15m to 30m, then add a custom 45m alarm through the same
        // canonical parser Quick Add already uses.
        assert!(
            !alarm_key(
                &mut state,
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
            )
            .unwrap()
        );
        for character in "\x7f\x7f\x7f30m".chars() {
            let code = if character == '\x7f' {
                KeyCode::Backspace
            } else {
                KeyCode::Char(character)
            };
            alarm_key(&mut state, KeyEvent::new(code, KeyModifiers::NONE)).unwrap();
        }
        assert!(
            alarm_key(
                &mut state,
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
            )
            .unwrap()
        );
        assert!(!alarm_key(&mut state, key('a')).unwrap());
        for _ in 0..ALARM_PRESETS.len() - 1 {
            alarm_key(&mut state, key('j')).unwrap();
        }
        assert!(
            !alarm_key(
                &mut state,
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
            )
            .unwrap()
        );
        for character in "45m".chars() {
            alarm_key(&mut state, key(character)).unwrap();
        }
        assert!(
            alarm_key(
                &mut state,
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
            )
            .unwrap()
        );
        let (alarms, mutation) = state.draft_alarms_and_mutation(true).unwrap();
        assert_eq!(
            alarms
                .iter()
                .map(|alarm| alarm.relative_seconds)
                .collect::<Vec<_>>(),
            vec![Some(-1800), Some(-2700)]
        );
        assert_eq!(mutation, AlarmMutation::Replace(alarms));

        // Delete both entries: this is an intentional clear, not Preserve.
        assert!(alarm_key(&mut state, key('d')).unwrap());
        assert!(alarm_key(&mut state, key('d')).unwrap());
        assert_eq!(
            state.draft_alarms_and_mutation(true).unwrap().1,
            AlarmMutation::Replace(vec![])
        );
    }

    #[test]
    fn alarm_editor_preserves_semantically_restored_sets_and_rejects_invalid_custom_input() {
        let original = Alarm {
            relative_seconds: Some(-900),
            absolute_date: None,
            is_editable: true,
        };
        let mut state = AlarmEditorState::from_existing(&[original]);
        alarm_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        )
        .unwrap();
        for character in "\x7f\x7f\x7f30m".chars() {
            let code = if character == '\x7f' {
                KeyCode::Backspace
            } else {
                KeyCode::Char(character)
            };
            alarm_key(&mut state, KeyEvent::new(code, KeyModifiers::NONE)).unwrap();
        }
        alarm_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        )
        .unwrap();
        alarm_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        )
        .unwrap();
        for character in "\x7f\x7f\x7f15m".chars() {
            let code = if character == '\x7f' {
                KeyCode::Backspace
            } else {
                KeyCode::Char(character)
            };
            alarm_key(&mut state, KeyEvent::new(code, KeyModifiers::NONE)).unwrap();
        }
        alarm_key(
            &mut state,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        )
        .unwrap();
        assert_eq!(
            state.draft_alarms_and_mutation(true).unwrap().1,
            AlarmMutation::Preserve
        );

        let mut empty = AlarmEditorState::from_existing(&[]);
        alarm_key(&mut empty, key('a')).unwrap();
        for _ in 0..ALARM_PRESETS.len() - 1 {
            alarm_key(&mut empty, key('j')).unwrap();
        }
        alarm_key(
            &mut empty,
            KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE),
        )
        .unwrap();
        for character in "nonsense".chars() {
            alarm_key(&mut empty, key(character)).unwrap();
        }
        assert!(
            alarm_key(
                &mut empty,
                KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE)
            )
            .is_err()
        );
        assert!(
            empty
                .display_in_timezone("UTC")
                .contains("Custom: nonsense")
        );
    }
}
