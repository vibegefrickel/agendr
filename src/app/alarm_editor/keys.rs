//! The keys of the alarm editor. Each step of the editor has its own handler.

use super::{
    ALARM_PRESETS, AbsoluteAlarmField, AlarmEditorState, AlarmInteraction, EditableAlarm,
    EditableAlarmData,
    text::{
        AbsoluteResolution, absolute_edit_buffers, parse_relative_alarm_duration,
        relative_duration_text, resolve_absolute_alarm,
    },
};
use crate::app::text_input::{TextKey, text_key};
use chrono::{DateTime, Utc};
use crossterm::event::{KeyCode, KeyEvent};
use tuilibr::text_field::TextField;

/// The result of a key: `None` for a key that the form handles, else whether the alarms
/// changed or the error to show.
type KeyResult = Option<Result<bool, String>>;

impl AlarmEditorState {
    /// Handles only the keys of the alarm list and its steps. `None` lets the form keep its
    /// navigation and its Esc.
    pub(in crate::app) fn handle_key(&mut self, key: KeyEvent, time_zone: &str) -> KeyResult {
        let data = match self {
            Self::NoAlarms { data } | Self::EditableBasic { data } => data,
            Self::ProtectedExisting => return None,
        };
        // Esc leaves every step and goes back to the list.
        if key.code == KeyCode::Esc && data.interaction != AlarmInteraction::Browse {
            data.interaction = AlarmInteraction::Browse;
            return Some(Ok(false));
        }
        match data.interaction {
            AlarmInteraction::Browse => data.handle_browse_key(key, time_zone),
            AlarmInteraction::Preset { .. } => data.handle_preset_key(key),
            AlarmInteraction::Custom { .. } | AlarmInteraction::Edit { .. } => {
                data.handle_duration_key(key)
            }
            AlarmInteraction::AbsoluteEdit { .. } => data.handle_absolute_key(key, time_zone),
            AlarmInteraction::AbsoluteAmbiguous { first, second } => {
                let date_time = match key.code {
                    KeyCode::Char('1') => first,
                    KeyCode::Char('2') => second,
                    _ => return Some(Ok(false)),
                };
                data.set_selected_absolute(date_time);
                Some(Ok(true))
            }
        }
    }
}

impl EditableAlarmData {
    /// Handles the list. The list is the one step that owns `a`, `d` and Enter.
    fn handle_browse_key(&mut self, key: KeyEvent, time_zone: &str) -> KeyResult {
        match key.code {
            KeyCode::Char('a') => {
                self.interaction = AlarmInteraction::Preset { selected: 0 };
                Some(Ok(false))
            }
            KeyCode::Char('d') if !self.alarms.is_empty() => {
                self.alarms.remove(self.selected);
                self.selected = self.selected.min(self.alarms.len().saturating_sub(1));
                Some(Ok(true))
            }
            KeyCode::Enter if !self.alarms.is_empty() => match self.alarms[self.selected] {
                EditableAlarm::Relative { relative_seconds } => {
                    self.interaction = AlarmInteraction::Edit {
                        buffer: relative_duration_text(relative_seconds).into(),
                    };
                    Some(Ok(false))
                }
                EditableAlarm::Absolute { date_time } => {
                    match absolute_edit_buffers(date_time, time_zone) {
                        Ok((date_buffer, time_buffer)) => {
                            self.interaction = AlarmInteraction::AbsoluteEdit {
                                date_buffer: date_buffer.into(),
                                time_buffer: time_buffer.into(),
                                field: AbsoluteAlarmField::Date,
                            };
                            Some(Ok(false))
                        }
                        Err(error) => Some(Err(error.to_string())),
                    }
                }
            },
            KeyCode::Char('j') | KeyCode::Down if !self.alarms.is_empty() => {
                self.selected = (self.selected + 1) % self.alarms.len();
                Some(Ok(false))
            }
            KeyCode::Char('k') | KeyCode::Up if !self.alarms.is_empty() => {
                self.selected = (self.selected + self.alarms.len() - 1) % self.alarms.len();
                Some(Ok(false))
            }
            _ => None,
        }
    }

    /// Handles the preset list. The last row opens the custom input.
    fn handle_preset_key(&mut self, key: KeyEvent) -> KeyResult {
        let AlarmInteraction::Preset { selected } = &mut self.interaction else {
            return None;
        };
        match key.code {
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
                    self.add_alarm(EditableAlarm::Relative { relative_seconds });
                    Some(Ok(true))
                } else {
                    self.interaction = AlarmInteraction::Custom {
                        buffer: TextField::default(),
                    };
                    Some(Ok(false))
                }
            }
            _ => Some(Ok(false)),
        }
    }

    /// Handles the duration input. A custom input adds an alarm, an edit replaces the selected
    /// alarm. `Ctrl-G` goes on to the form, which opens the external editor.
    fn handle_duration_key(&mut self, key: KeyEvent) -> KeyResult {
        let (AlarmInteraction::Custom { buffer } | AlarmInteraction::Edit { buffer }) =
            &mut self.interaction
        else {
            return None;
        };
        match text_key(&key, buffer) {
            Some(TextKey::Edited(changed)) => return Some(Ok(changed)),
            // The form opens the external editor.
            Some(TextKey::OpenEditor) => return None,
            None => {}
        }
        match key.code {
            KeyCode::Enter => {
                let relative_seconds = match parse_relative_alarm_duration(buffer.text()) {
                    Ok(seconds) => seconds,
                    Err(error) => return Some(Err(error)),
                };
                let alarm = EditableAlarm::Relative { relative_seconds };
                if matches!(self.interaction, AlarmInteraction::Edit { .. }) {
                    self.alarms[self.selected] = alarm;
                    self.interaction = AlarmInteraction::Browse;
                } else {
                    self.add_alarm(alarm);
                }
                Some(Ok(true))
            }
            _ => Some(Ok(false)),
        }
    }

    /// Handles the date and time input of an absolute alarm. Tab switches the field.
    fn handle_absolute_key(&mut self, key: KeyEvent, time_zone: &str) -> KeyResult {
        let AlarmInteraction::AbsoluteEdit {
            date_buffer,
            time_buffer,
            field,
        } = &mut self.interaction
        else {
            return None;
        };
        let text = match field {
            AbsoluteAlarmField::Date => &mut *date_buffer,
            AbsoluteAlarmField::Time => &mut *time_buffer,
        };
        match text_key(&key, text) {
            Some(TextKey::Edited(changed)) => return Some(Ok(changed)),
            // The form opens the external editor.
            Some(TextKey::OpenEditor) => return None,
            None => {}
        }
        match key.code {
            KeyCode::Tab => {
                *field = match *field {
                    AbsoluteAlarmField::Date => AbsoluteAlarmField::Time,
                    AbsoluteAlarmField::Time => AbsoluteAlarmField::Date,
                };
                Some(Ok(false))
            }
            KeyCode::Enter => {
                match resolve_absolute_alarm(date_buffer.text(), time_buffer.text(), time_zone) {
                    Ok(AbsoluteResolution::Single(date_time)) => {
                        self.set_selected_absolute(date_time);
                        Some(Ok(true))
                    }
                    Ok(AbsoluteResolution::Ambiguous(first, second)) => {
                        self.interaction = AlarmInteraction::AbsoluteAmbiguous { first, second };
                        Some(Ok(false))
                    }
                    Err(error) => Some(Err(error.to_string())),
                }
            }
            _ => Some(Ok(false)),
        }
    }

    /// Adds `alarm` at the end of the list, selects it and goes back to the list.
    fn add_alarm(&mut self, alarm: EditableAlarm) {
        self.alarms.push(alarm);
        self.selected = self.alarms.len() - 1;
        self.interaction = AlarmInteraction::Browse;
    }

    /// Gives the selected alarm the instant `date_time` and goes back to the list.
    fn set_selected_absolute(&mut self, date_time: DateTime<Utc>) {
        self.alarms[self.selected] = EditableAlarm::Absolute { date_time };
        self.interaction = AlarmInteraction::Browse;
    }
}
