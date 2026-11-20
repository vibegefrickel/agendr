use super::*;
use crate::app::Clock;
use crate::test_time::zoned;
use crate::{
    app::{
        App, Modal,
        event_form::{EventForm, FormField},
    },
    config::Config,
    model::{CalendarInfo, CalendarPermissions, Snapshot},
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::{civil::date, tz::TimeZone};

mod ends;
mod save;
mod syntax;
mod weekday;

/// The zone of the rule tests that need no local day.
const UTC_ZONE: TimeZone = TimeZone::UTC;

/// Saves a weekly 09:00 form that repeats until `until` and gives its rule.
fn saved_until_rule(zone: &TimeZone, until: &str) -> RecurrenceRule {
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
        is_default: false,
    };
    let clock = Clock::Fixed(zoned(zone, date(2026, 11, 3).at(8, 0, 0, 0)));
    let date = date(2026, 11, 3);
    let mut form = EventForm::new(0, std::slice::from_ref(&calendar), date, 9 * 60, 60, &clock);
    form.title = "Planning".into();
    form.time_zone = zone.iana_name().unwrap().into();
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
        .to_draft(std::slice::from_ref(&calendar), &clock)
        .unwrap();
    draft.recurrence[0].clone()
}

/// Builds a rule without an end.
fn plain_rule(frequency: RecurrenceFrequency, interval: u32, days: &[&str]) -> RecurrenceRule {
    RecurrenceRule {
        frequency,
        interval,
        days_of_week: days.iter().map(|day| (*day).to_owned()).collect(),
        occurrence_count: None,
        end_date: None,
    }
}

#[test]
fn wrapped_index_wraps_at_both_ends() {
    assert_eq!(wrapped_index(0, 1, 3), 1);
    assert_eq!(wrapped_index(2, 1, 3), 0);
    assert_eq!(wrapped_index(0, -1, 3), 2);
    assert_eq!(wrapped_index(6, 8, 7), 0);
    assert_eq!(wrapped_index(0, -15, 7), 6);
}
