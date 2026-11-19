use super::instant;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

/// An alarm of an event. agendr edits only relative alarms and keeps every other kind.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Alarm {
    /// The seconds from the event start to the alarm. A negative value is before the start.
    #[serde(default)]
    pub relative_seconds: Option<i64>,
    /// The time of an absolute alarm in UTC.
    #[serde(default, with = "instant::serde_wire::option")]
    pub absolute_date: Option<Timestamp>,
    /// The helper sets this flag. An alarm from an older cache has no flag, and agendr then treats
    /// it as protected.
    #[serde(default)]
    pub is_editable: bool,
}

/// What an update does with the alarms of the event. A create always sends a full alarm list,
/// because a new event has no alarms to keep.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(tag = "kind", content = "alarms", rename_all = "camelCase")]
pub enum AlarmMutation {
    /// The update keeps the alarms that the event has.
    #[default]
    Preserve,
    /// The update replaces the alarms with this list.
    Replace(Vec<Alarm>),
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::assert_wire_round_trip;
    use crate::test_time::utc;

    #[test]
    fn alarms_round_trip_with_camel_case_fields() {
        let relative = Alarm {
            relative_seconds: Some(-900),
            absolute_date: None,
            is_editable: true,
        };
        let absolute = Alarm {
            relative_seconds: None,
            absolute_date: Some(utc(2026, 9, 10, 8, 0, 0)),
            is_editable: false,
        };
        assert_wire_round_trip(
            &vec![relative, absolute],
            serde_json::json!([
                { "relativeSeconds": -900, "absoluteDate": null, "isEditable": true },
                {
                    "relativeSeconds": null,
                    "absoluteDate": "2026-09-10T08:00:00Z",
                    "isEditable": false,
                },
            ]),
        );
    }

    #[test]
    fn alarm_mutation_round_trips_as_a_tagged_kind() {
        assert_wire_round_trip(
            &AlarmMutation::Preserve,
            serde_json::json!({ "kind": "preserve" }),
        );
        let alarm = Alarm {
            relative_seconds: Some(0),
            absolute_date: None,
            is_editable: true,
        };
        assert_wire_round_trip(
            &AlarmMutation::Replace(vec![alarm]),
            serde_json::json!({
                "kind": "replace",
                "alarms": [{ "relativeSeconds": 0, "absoluteDate": null, "isEditable": true }],
            }),
        );
    }
}
