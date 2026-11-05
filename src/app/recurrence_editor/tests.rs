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
    let state = RecurrenceEditorState::from_rules_in(std::slice::from_ref(&existing), UTC_ZONE);
    assert_eq!(
        state.to_rules(start, UTC_ZONE).unwrap(),
        vec![existing.clone()]
    );

    let unsupported = vec![existing.clone(), existing];
    let state = RecurrenceEditorState::from_rules_in(&unsupported, UTC_ZONE);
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
fn validation_errors_have_the_exact_status_text() {
    use RecurrenceValidationError as Error;
    let texts = [
        (Error::InvalidInterval, "Repeat interval must be at least 1"),
        (
            Error::MissingWeeklyDay,
            "Select at least one weekday for weekly repeats",
        ),
        (Error::InvalidEndDate, "Repeat end date must use YYYY-MM-DD"),
        (
            Error::EndDateBeforeStart,
            "Repeat end date must be on or after the event start date",
        ),
        (
            Error::InvalidOccurrenceCount,
            "Repeat occurrence count must be a positive integer",
        ),
        (
            Error::InvalidExistingEndCondition,
            "Resolve the existing recurrence end condition before saving",
        ),
    ];
    for (error, text) in texts {
        assert_eq!(error.to_string(), text);
    }
}

#[test]
fn a_rule_with_a_date_and_a_count_loads_as_an_invalid_end() {
    let mut rule = plain_rule(RecurrenceFrequency::Daily, 1, &[]);
    rule.end_date = Some(Utc.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap());
    rule.occurrence_count = Some(3);
    let RecurrenceEditorState::Structured(data) =
        RecurrenceEditorState::from_rules_in(&[rule], UTC_ZONE)
    else {
        panic!("a rule with two ends is structured");
    };
    assert_eq!(data.end_mode, RecurrenceEndMode::InvalidExisting);
    assert_eq!(data.end_date_buffer, "2026-12-24");
    assert_eq!(data.occurrence_count_buffer, "3");
}

#[test]
fn to_rule_rejects_a_zero_interval_and_a_weekly_rule_without_days() {
    let start = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    // The load gives such rules as Unsupported, so the form never holds this state. The guards
    // protect `to_rule` if a caller builds the data by hand.
    let zero = RecurrenceEditorData::from_rule(plain_rule(RecurrenceFrequency::Daily, 0, &[]));
    assert_eq!(
        zero.to_rule(start, UTC_ZONE),
        Err(RecurrenceValidationError::InvalidInterval)
    );
    let no_days = RecurrenceEditorData::from_rule(plain_rule(RecurrenceFrequency::Weekly, 1, &[]));
    assert_eq!(
        no_days.to_rule(start, UTC_ZONE),
        Err(RecurrenceValidationError::MissingWeeklyDay)
    );
    // A daily rule needs no weekday.
    let daily = RecurrenceEditorData::from_rule(plain_rule(RecurrenceFrequency::Daily, 1, &[]));
    assert!(daily.to_rule(start, UTC_ZONE).is_ok());
}

#[test]
fn rules_that_the_controls_cannot_show_load_as_unsupported() {
    let zero = plain_rule(RecurrenceFrequency::Daily, 0, &[]);
    let no_days = plain_rule(RecurrenceFrequency::Weekly, 1, &[]);
    for rule in [zero, no_days] {
        assert!(matches!(
            RecurrenceEditorState::from_rules_in(std::slice::from_ref(&rule), UTC_ZONE),
            RecurrenceEditorState::Unsupported { .. }
        ));
    }
    assert!(matches!(
        RecurrenceEditorState::from_rules_in(
            &[plain_rule(RecurrenceFrequency::Monthly, 1, &[])],
            UTC_ZONE,
        ),
        RecurrenceEditorState::Structured(_)
    ));
}

#[test]
fn weekday_codes_round_trip_and_unknown_codes_give_none() {
    let codes = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    for (day, code) in WeekdayCursor::ALL.into_iter().zip(codes) {
        assert_eq!(day.code(), code);
        assert_eq!(WeekdayCursor::from_code(code), Some(day));
    }
    assert_eq!(WeekdayCursor::from_code("XX"), None);
    assert_eq!(WeekdayCursor::from_code("mo"), None);
}

#[test]
fn chrono_weekdays_map_to_the_weekday_row() {
    // 2026-11-02 is a Monday.
    let monday = NaiveDate::from_ymd_opt(2026, 11, 2).unwrap();
    for (offset, day) in WeekdayCursor::ALL.into_iter().enumerate() {
        let date = monday + chrono::Duration::days(i64::try_from(offset).unwrap());
        assert_eq!(WeekdayCursor::from_weekday(date.weekday()), day);
    }
}

#[test]
fn the_weekday_cursor_wraps_in_both_directions() {
    assert_eq!(WeekdayCursor::Sunday.move_by(1), WeekdayCursor::Monday);
    assert_eq!(WeekdayCursor::Monday.move_by(-1), WeekdayCursor::Sunday);
    assert_eq!(WeekdayCursor::Tuesday.move_by(2), WeekdayCursor::Thursday);
}

#[test]
fn summary_and_label_cover_none_unsupported_and_each_frequency() {
    assert_eq!(RecurrenceEditorState::none().summary(), "Does not repeat");
    assert_eq!(RecurrenceEditorState::none().picker_label(), "Never");

    let unsupported = RecurrenceEditorState::Unsupported {
        original_rules: vec![],
        summary: "Repeats every day".into(),
    };
    assert_eq!(
        unsupported.summary(),
        "Custom / unsupported: Repeats every day"
    );
    assert_eq!(
        unsupported.picker_label(),
        "Custom / Unsupported recurrence"
    );

    let labels = [
        (RecurrenceFrequency::Daily, "Daily"),
        (RecurrenceFrequency::Weekly, "Weekly"),
        (RecurrenceFrequency::Monthly, "Monthly"),
        (RecurrenceFrequency::Yearly, "Yearly"),
    ];
    for (frequency, label) in labels {
        let rule = plain_rule(frequency, 1, &["MO"]);
        assert_eq!(
            RecurrenceEditorState::from_rules_in(&[rule], UTC_ZONE).picker_label(),
            label
        );
    }
}

#[test]
fn summary_appends_the_end_only_when_it_is_valid() {
    let mut rule = plain_rule(RecurrenceFrequency::Daily, 1, &[]);
    rule.end_date = Some(Utc.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap());
    let state = RecurrenceEditorState::from_rules_in(&[rule], UTC_ZONE);
    assert_eq!(state.summary(), "Repeats every day Until 24 Dec 2026");

    let mut rule = plain_rule(RecurrenceFrequency::Daily, 1, &[]);
    rule.occurrence_count = Some(4);
    let state = RecurrenceEditorState::from_rules_in(&[rule], UTC_ZONE);
    assert_eq!(state.summary(), "Repeats every day For 4 occurrences");

    // A count of 0 is not valid: the summary shows no end.
    let mut rule = plain_rule(RecurrenceFrequency::Daily, 1, &[]);
    rule.occurrence_count = Some(0);
    let state = RecurrenceEditorState::from_rules_in(&[rule], UTC_ZONE);
    let RecurrenceEditorState::Structured(data) = &state else {
        panic!("a rule with a zero count is structured");
    };
    assert_eq!(data.end_mode, RecurrenceEndMode::AfterOccurrences);
    assert_eq!(data.validated_occurrence_count, None);
    assert_eq!(state.summary(), "Repeats every day");

    // A rule with two ends is not valid: the summary shows no end.
    let mut rule = plain_rule(RecurrenceFrequency::Daily, 1, &[]);
    rule.end_date = Some(Utc.with_ymd_and_hms(2026, 12, 24, 10, 0, 0).unwrap());
    rule.occurrence_count = Some(4);
    let state = RecurrenceEditorState::from_rules_in(&[rule], UTC_ZONE);
    let RecurrenceEditorState::Structured(data) = &state else {
        panic!("a rule with two ends is structured");
    };
    assert_eq!(data.end_mode, RecurrenceEndMode::InvalidExisting);
    assert_eq!(state.summary(), "Repeats every day");
}

#[test]
fn an_end_date_on_a_day_that_the_zone_skips_is_rejected() {
    // Samoa skipped 2011-12-30 at the date line. 23:59:59 does not exist on that day.
    let apia = ClockZone::Named(chrono_tz::Pacific::Apia);
    let start = NaiveDate::from_ymd_opt(2011, 12, 1).unwrap();
    let mut data = RecurrenceEditorData::from_rule(plain_rule(RecurrenceFrequency::Daily, 1, &[]));
    data.end_mode = RecurrenceEndMode::OnDate;
    data.end_date_buffer = "2011-12-30".into();
    assert_eq!(
        data.to_rule(start, apia),
        Err(RecurrenceValidationError::InvalidEndDate)
    );
    data.end_date_buffer = "2011-12-31".into();
    assert!(data.to_rule(start, apia).is_ok());
}

#[test]
fn an_end_date_covers_the_end_of_the_local_day() {
    let start = NaiveDate::from_ymd_opt(2026, 12, 1).unwrap();
    let mut data = RecurrenceEditorData::from_rule(plain_rule(RecurrenceFrequency::Daily, 1, &[]));
    data.end_mode = RecurrenceEndMode::OnDate;
    data.end_date_buffer = "2026-12-24".into();
    let rule = data.to_rule(start, UTC_ZONE).unwrap();
    assert_eq!(
        rule.end_date,
        Some(Utc.with_ymd_and_hms(2026, 12, 24, 23, 59, 59).unwrap())
    );
}

#[test]
fn an_unsupported_state_ignores_the_mode_cycle() {
    let rules = vec![
        plain_rule(RecurrenceFrequency::Daily, 1, &[]),
        plain_rule(RecurrenceFrequency::Monthly, 1, &[]),
    ];
    let mut state = RecurrenceEditorState::from_rules_in(&rules, UTC_ZONE);
    let before = state.clone();
    state.cycle_mode(1, NaiveDate::from_ymd_opt(2026, 12, 1).unwrap());
    assert_eq!(state, before);
}

#[test]
fn parse_recurrence_reads_none_and_rejects_bad_text() {
    assert_eq!(parse_recurrence("").unwrap(), vec![]);
    assert_eq!(parse_recurrence("  NONE ").unwrap(), vec![]);
    assert_eq!(
        parse_recurrence("fortnightly").unwrap_err(),
        "Repeat must be none, daily, weekly, monthly, or yearly"
    );
    assert_eq!(
        parse_recurrence("daily:abc").unwrap_err(),
        "Repeat interval must be a number"
    );
    assert_eq!(
        parse_recurrence("daily:0").unwrap_err(),
        "Repeat interval must be at least 1"
    );
}

#[test]
fn parse_recurrence_defaults_the_interval_and_normalizes_days() {
    let rule = parse_recurrence("Weekly::mo,,th").unwrap().remove(0);
    assert_eq!(rule.interval, 1);
    assert_eq!(rule.days_of_week, ["MO", "TH"]);
    assert_eq!(
        parse_recurrence("MONTHLY").unwrap(),
        vec![plain_rule(RecurrenceFrequency::Monthly, 1, &[])]
    );
    assert_eq!(
        parse_recurrence("daily:3").unwrap(),
        vec![plain_rule(RecurrenceFrequency::Daily, 3, &[])]
    );
    assert_eq!(
        parse_recurrence("yearly").unwrap(),
        vec![plain_rule(RecurrenceFrequency::Yearly, 1, &[])]
    );
}

#[test]
fn humanize_covers_every_frequency_interval_and_weekday() {
    assert_eq!(humanize_recurrence(&[]), "Does not repeat");
    let cases = [
        (RecurrenceFrequency::Daily, 1, "Repeats every day"),
        (RecurrenceFrequency::Daily, 3, "Repeats every 3 days"),
        (RecurrenceFrequency::Weekly, 1, "Repeats every week"),
        (RecurrenceFrequency::Weekly, 2, "Repeats every 2 weeks"),
        (RecurrenceFrequency::Monthly, 1, "Repeats every month"),
        (RecurrenceFrequency::Monthly, 2, "Repeats every 2 months"),
        (RecurrenceFrequency::Yearly, 1, "Repeats every year"),
        (RecurrenceFrequency::Yearly, 5, "Repeats every 5 years"),
        // An interval of 0 reads as 1.
        (RecurrenceFrequency::Daily, 0, "Repeats every day"),
    ];
    for (frequency, interval, text) in cases {
        assert_eq!(
            humanize_recurrence(&[plain_rule(frequency, interval, &[])]),
            text
        );
    }
    let all = plain_rule(
        RecurrenceFrequency::Weekly,
        1,
        &["MO", "TU", "WE", "TH", "FR", "SA", "SU", "XX"],
    );
    assert_eq!(
        humanize_recurrence(&[all]),
        "Repeats every week on Monday, Tuesday, Wednesday, Thursday, Friday, Saturday, \
         Sunday, XX"
    );
}
