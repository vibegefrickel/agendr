//! The alarm editor of the event form.

mod keys;
mod text;

use crate::model::{Alarm, AlarmMutation, TimeZoneProvenance};
use jiff::Timestamp;
use std::fmt;
use text::{format_absolute_alarm, relative_alarm_label, zone_offset};
use tuilibr::text_field::TextField;

/// The alarms of the form. Alarms that the editor cannot write back stay protected.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlarmEditorState {
    /// The form has no alarm. The data holds the choices for a new alarm.
    NoAlarms {
        /// The choices for a new alarm.
        data: EditableAlarmData,
    },
    /// The form has one alarm that the editor can write back. The data holds its choices.
    EditableBasic {
        /// The alarm and its choices.
        data: EditableAlarmData,
    },
    /// The event has alarms that the editor cannot write back. The form keeps them as they are.
    ProtectedExisting,
}

/// The row of a text step of the alarm editor: the text before the field, the field and the
/// hint after it.
#[derive(Debug)]
pub struct AlarmTextInput<'a> {
    /// The text before the field.
    pub prefix: String,
    /// The text field that receives the typed keys.
    pub field: &'a TextField,
    /// The hint after the field.
    pub suffix: String,
}

/// The key hint after the fields of an absolute alarm.
const ABSOLUTE_HINT: &str = "(Tab field · Enter save · Esc cancel)";

/// One alarm that the editor can change and write back without loss.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditableAlarm {
    /// The signed offset of `EKAlarm.relativeOffset`. Zero is the event time, and negative
    /// values are before it.
    Relative {
        /// The offset in seconds from the event start.
        relative_seconds: i64,
    },
    /// A UTC instant. The editor resolves the local time and its DST gaps before it stores one.
    Absolute {
        /// The instant of the alarm in UTC.
        date_time: Timestamp,
    },
}

/// The reason why an alarm or its text is not valid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlarmValidationError {
    /// The payload of the alarm has no valid shape.
    InvalidPayload,
    /// The relative offset is after the event start.
    UnsupportedRelativeOffset,
    /// The date text does not use `YYYY-MM-DD`.
    InvalidDate,
    /// The time text does not use `HH:MM`.
    InvalidTime,
    /// The time zone of the event is not valid.
    InvalidTimeZone,
    /// The local time falls into a DST gap.
    NonexistentLocalTime,
    /// The local time happens twice at the end of DST.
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
    /// Reads an alarm from the helper. An alarm that does not round-trip gives an error.
    const fn from_alarm(alarm: &Alarm) -> Result<Self, AlarmValidationError> {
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

    /// Gives the alarm that the save sends to the helper.
    const fn to_alarm(&self) -> Result<Alarm, AlarmValidationError> {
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

    /// Gives the label of the alarm. An absolute alarm shows its time in `time_zone`.
    fn display_in_timezone(&self, time_zone: &str) -> String {
        match self {
            Self::Relative { relative_seconds } => relative_alarm_label(*relative_seconds),
            Self::Absolute { date_time } => format_absolute_alarm(*date_time, time_zone),
        }
    }
}

/// The alarm list of the form, the alarms that the event had and the open interaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditableAlarmData {
    original: Vec<Alarm>,
    alarms: Vec<EditableAlarm>,
    selected: usize,
    interaction: AlarmInteraction,
}

/// The step of the alarm editor that receives the keys.
#[derive(Debug, Clone, PartialEq, Eq)]
enum AlarmInteraction {
    Browse,
    Preset {
        selected: usize,
    },
    Custom {
        buffer: TextField,
    },
    Edit {
        buffer: TextField,
    },
    AbsoluteEdit {
        date_buffer: TextField,
        time_buffer: TextField,
        field: AbsoluteAlarmField,
    },
    AbsoluteAmbiguous {
        first: Timestamp,
        second: Timestamp,
    },
}

/// The text field of an absolute alarm that receives the typed characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AbsoluteAlarmField {
    Date,
    Time,
}

/// The offsets of the preset list. `None` is the row that opens the custom input.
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
    /// Gives the alarms of a new event: one alarm 15 minutes before the start.
    pub(super) fn new_event() -> Self {
        Self::EditableBasic {
            data: EditableAlarmData::browse(
                vec![],
                vec![EditableAlarm::Relative {
                    relative_seconds: -15 * 60,
                }],
            ),
        }
    }

    /// Reads the alarms of an event. One alarm that the editor cannot write back protects all.
    pub(super) fn from_existing(alarms: &[Alarm]) -> Self {
        if alarms.is_empty() {
            Self::NoAlarms {
                data: EditableAlarmData::browse(vec![], vec![]),
            }
        } else if let Ok(entries) = alarms
            .iter()
            .map(EditableAlarm::from_alarm)
            .collect::<Result<Vec<_>, _>>()
        {
            Self::EditableBasic {
                data: EditableAlarmData::browse(alarms.to_vec(), entries),
            }
        } else {
            Self::ProtectedExisting
        }
    }

    /// Reads the alarms of an opened event. On an all-day event, a relative alarm or an absolute
    /// alarm without the explicit zone of the event keeps the list protected.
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

    /// Gives the text of the alarm row in the form.
    pub(super) fn display_in_timezone(&self, time_zone: &str) -> String {
        match self {
            Self::NoAlarms { data } | Self::EditableBasic { data } => data.display(time_zone),
            Self::ProtectedExisting => "Custom / protected alarm".into(),
        }
    }

    /// Gives the alarm list without the cursor and the key hint, for the read-only form.
    pub(super) fn list_in_timezone(&self, time_zone: &str) -> String {
        match self {
            Self::NoAlarms { data } | Self::EditableBasic { data } => data.list(time_zone),
            Self::ProtectedExisting => "Custom / protected alarm".into(),
        }
    }

    /// Gives the text step of the alarm row split around its field, so that the renderer can
    /// draw the cursor.
    pub fn text_input(&self) -> Option<AlarmTextInput<'_>> {
        match self {
            Self::NoAlarms { data } | Self::EditableBasic { data } => data.text_input(),
            Self::ProtectedExisting => None,
        }
    }

    /// Gives the field of the open text step, so that the typed keys and the editor reach it.
    pub(super) const fn text_field_mut(&mut self) -> Option<&mut TextField> {
        match self {
            Self::NoAlarms { data } | Self::EditableBasic { data } => data.text_field_mut(),
            Self::ProtectedExisting => None,
        }
    }

    /// Gives the alarms of the draft and the alarm change of the save. An unchanged list on an
    /// update keeps the alarms of the event untouched.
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

    /// Tells whether the editor keeps the alarms of the event untouched.
    pub(super) const fn is_protected(&self) -> bool {
        matches!(self, Self::ProtectedExisting)
    }

    /// Tells whether the list holds a relative alarm. An all-day event cannot keep one, because its
    /// offset counts from midnight.
    pub(super) fn has_relative_alarm(&self) -> bool {
        matches!(self, Self::NoAlarms { data } | Self::EditableBasic { data }
            if data.alarms.iter().any(|alarm| matches!(alarm, EditableAlarm::Relative { .. })))
    }

    /// Tells whether the alarm list is in its browse step, where `a` opens the presets.
    pub(super) fn is_browsing(&self) -> bool {
        matches!(self, Self::NoAlarms { data } | Self::EditableBasic { data } if data.interaction == AlarmInteraction::Browse)
    }

    /// Tells whether an all-day event can edit this list: it holds only absolute alarms.
    pub(super) fn allows_all_day_actions(&self) -> bool {
        matches!(self, Self::EditableBasic { data } if !data.alarms.is_empty() && data.alarms.iter().all(|alarm| matches!(alarm, EditableAlarm::Absolute { .. })))
    }
}

impl EditableAlarmData {
    /// Gives a list in the browse step with the first alarm selected.
    const fn browse(original: Vec<Alarm>, alarms: Vec<EditableAlarm>) -> Self {
        Self {
            original,
            alarms,
            selected: 0,
            interaction: AlarmInteraction::Browse,
        }
    }

    /// Converts every alarm of the list for the save.
    fn to_alarms(&self) -> Result<Vec<Alarm>, AlarmValidationError> {
        self.alarms.iter().map(EditableAlarm::to_alarm).collect()
    }

    /// Gives the alarms of the list, or "None", without a cursor and without a key hint.
    fn list(&self, time_zone: &str) -> String {
        if self.alarms.is_empty() {
            return "None".into();
        }
        self.alarms
            .iter()
            .map(|alarm| alarm.display_in_timezone(time_zone))
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// Gives the alarm row: the list in the browse step, else the prompt of the open step.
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
            AlarmInteraction::Custom { .. }
            | AlarmInteraction::Edit { .. }
            | AlarmInteraction::AbsoluteEdit { .. } => self.text_input().map_or_default(|input| {
                format!("{}{}{}", input.prefix, input.field.text(), input.suffix)
            }),
            AlarmInteraction::AbsoluteAmbiguous { first, second } => format!(
                "Ambiguous local time: 1 {} · 2 {} · Esc cancel",
                zone_offset(*first, time_zone),
                zone_offset(*second, time_zone)
            ),
        }
    }

    /// Splits the row of a text step around its field, so that the renderer can put the cursor
    /// into the field.
    fn text_input(&self) -> Option<AlarmTextInput<'_>> {
        let (prefix, field, suffix) = match &self.interaction {
            AlarmInteraction::Custom { buffer } => (
                "Custom: ".to_owned(),
                buffer,
                " (5m, 2h, 1d · Enter add · Esc cancel)".to_owned(),
            ),
            AlarmInteraction::Edit { buffer } => (
                "Edit: ".to_owned(),
                buffer,
                " (5m, 2h, 1d · Enter save · Esc cancel)".to_owned(),
            ),
            AlarmInteraction::AbsoluteEdit {
                date_buffer,
                time_buffer,
                field: AbsoluteAlarmField::Date,
            } => (
                "Absolute date: ".to_owned(),
                date_buffer,
                format!(" {} {ABSOLUTE_HINT}", time_buffer.text()),
            ),
            AlarmInteraction::AbsoluteEdit {
                date_buffer,
                time_buffer,
                field: AbsoluteAlarmField::Time,
            } => (
                format!("Absolute time: {} ", date_buffer.text()),
                time_buffer,
                format!(" {ABSOLUTE_HINT}"),
            ),
            _ => return None,
        };
        Some(AlarmTextInput {
            prefix,
            field,
            suffix,
        })
    }

    /// Gives the field of a text step that receives the typed keys.
    const fn text_field_mut(&mut self) -> Option<&mut TextField> {
        match &mut self.interaction {
            AlarmInteraction::Custom { buffer } | AlarmInteraction::Edit { buffer } => Some(buffer),
            AlarmInteraction::AbsoluteEdit {
                date_buffer,
                time_buffer,
                field,
            } => Some(match field {
                AbsoluteAlarmField::Date => date_buffer,
                AbsoluteAlarmField::Time => time_buffer,
            }),
            _ => None,
        }
    }
}

/// Refuses an alarm with both or neither of an offset and an instant. The helper cannot
/// write such an alarm.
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

#[cfg(test)]
mod tests;
