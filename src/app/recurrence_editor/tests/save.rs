use super::*;
use crate::model::instant;

#[test]
fn recurrence_save_conversion_materializes_each_end_condition() {
    let start = date(2026, 12, 1);
    let base = RecurrenceRule {
        frequency: RecurrenceFrequency::Weekly,
        interval: 2,
        days_of_week: vec!["MO".into(), "WE".into()],
        occurrence_count: None,
        end_date: None,
    };

    let data = RecurrenceEditorData::from_rule(base.clone());
    assert_eq!(data.to_rule(start, &UTC_ZONE).unwrap(), base);

    let mut until = RecurrenceEditorData::from_rule(base.clone());
    until.end_mode = RecurrenceEndMode::OnDate;
    until.end_date_buffer = "2026-12-31".into();
    let rule = until.to_rule(start, &UTC_ZONE).unwrap();
    assert_eq!(rule.interval, 2);
    assert_eq!(rule.days_of_week, ["MO", "WE"]);
    assert_eq!(rule.occurrence_count, None);
    assert_eq!(
        instant::utc_datetime(rule.end_date.unwrap()).date(),
        date(2026, 12, 31)
    );

    let mut count = RecurrenceEditorData::from_rule(base);
    count.end_mode = RecurrenceEndMode::AfterOccurrences;
    count.occurrence_count_buffer = "10".into();
    let rule = count.to_rule(start, &UTC_ZONE).unwrap();
    assert_eq!(rule.occurrence_count, Some(10));
    assert_eq!(rule.end_date, None);
}

#[test]
fn an_unchanged_end_date_keeps_its_instant() {
    let zone = crate::test_time::berlin();
    let end = zoned(&zone, date(2026, 12, 31).at(0, 0, 0, 0)).timestamp();
    let rule = RecurrenceRule {
        frequency: RecurrenceFrequency::Weekly,
        interval: 1,
        days_of_week: vec!["TH".into()],
        occurrence_count: None,
        end_date: Some(end),
    };
    let data = RecurrenceEditorData::from_rule_in(rule.clone(), &zone);
    assert_eq!(data.to_rule(date(2026, 12, 3), &zone).unwrap(), rule);
}

#[test]
fn a_count_with_outer_spaces_saves_like_its_preview() {
    let mut count = RecurrenceEditorData::from_rule(RecurrenceRule {
        frequency: RecurrenceFrequency::Daily,
        interval: 1,
        days_of_week: vec![],
        occurrence_count: None,
        end_date: None,
    });
    count.end_mode = RecurrenceEndMode::AfterOccurrences;
    count.occurrence_count_buffer = " 3".into();
    count.refresh_occurrence_count_validation();
    assert_eq!(count.validated_occurrence_count, Some(3));
    let rule = count.to_rule(date(2026, 12, 1), &UTC_ZONE).unwrap();
    assert_eq!(rule.occurrence_count, Some(3));
}

#[test]
fn recurrence_save_conversion_rejects_invalid_buffers_and_existing_conflicts() {
    let start = date(2026, 12, 1);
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
            date.to_rule(start, &UTC_ZONE),
            Err(RecurrenceValidationError::InvalidEndDate)
        );
    }
    date.end_date_buffer = "2026-11-30".into();
    assert_eq!(
        date.to_rule(start, &UTC_ZONE),
        Err(RecurrenceValidationError::EndDateBeforeStart)
    );

    let mut count = RecurrenceEditorData::from_rule(base.clone());
    count.end_mode = RecurrenceEndMode::AfterOccurrences;
    for buffer in ["", "0", "abc"] {
        count.occurrence_count_buffer = buffer.into();
        assert_eq!(
            count.to_rule(start, &UTC_ZONE),
            Err(RecurrenceValidationError::InvalidOccurrenceCount)
        );
    }
    let mut invalid_existing = RecurrenceEditorData::from_rule(base);
    invalid_existing.end_mode = RecurrenceEndMode::InvalidExisting;
    assert_eq!(
        invalid_existing.to_rule(start, &UTC_ZONE),
        Err(RecurrenceValidationError::InvalidExistingEndCondition)
    );
}

#[test]
fn recurrence_state_preserves_existing_and_unsupported_rules_on_save() {
    let start = date(2026, 12, 1);
    let existing = RecurrenceRule {
        frequency: RecurrenceFrequency::Weekly,
        interval: 2,
        days_of_week: vec!["MO".into(), "WE".into()],
        occurrence_count: Some(5),
        end_date: None,
    };
    let state = RecurrenceEditorState::from_rules_in(std::slice::from_ref(&existing), &UTC_ZONE);
    assert_eq!(
        state.to_rules(start, &UTC_ZONE).unwrap(),
        vec![existing.clone()]
    );

    let unsupported = vec![existing.clone(), existing];
    let state = RecurrenceEditorState::from_rules_in(&unsupported, &UTC_ZONE);
    assert_eq!(state.to_rules(start, &UTC_ZONE).unwrap(), unsupported);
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
fn to_rule_rejects_a_zero_interval_and_a_weekly_rule_without_days() {
    let start = date(2026, 12, 1);
    // The load gives such rules as Unsupported, so the form never holds this state. If a caller
    // builds the data by hand, the guards protect `to_rule`.
    let zero = RecurrenceEditorData::from_rule(plain_rule(RecurrenceFrequency::Daily, 0, &[]));
    assert_eq!(
        zero.to_rule(start, &UTC_ZONE),
        Err(RecurrenceValidationError::InvalidInterval)
    );
    let no_days = RecurrenceEditorData::from_rule(plain_rule(RecurrenceFrequency::Weekly, 1, &[]));
    assert_eq!(
        no_days.to_rule(start, &UTC_ZONE),
        Err(RecurrenceValidationError::MissingWeeklyDay)
    );
    // A daily rule needs no weekday.
    let daily = RecurrenceEditorData::from_rule(plain_rule(RecurrenceFrequency::Daily, 1, &[]));
    daily.to_rule(start, &UTC_ZONE).unwrap();
}

#[test]
fn rules_that_the_controls_cannot_show_load_as_unsupported() {
    let zero = plain_rule(RecurrenceFrequency::Daily, 0, &[]);
    let no_days = plain_rule(RecurrenceFrequency::Weekly, 1, &[]);
    for rule in [zero, no_days] {
        assert!(matches!(
            RecurrenceEditorState::from_rules_in(std::slice::from_ref(&rule), &UTC_ZONE),
            RecurrenceEditorState::Unsupported { .. }
        ));
    }
    assert!(matches!(
        RecurrenceEditorState::from_rules_in(
            &[plain_rule(RecurrenceFrequency::Monthly, 1, &[])],
            &UTC_ZONE,
        ),
        RecurrenceEditorState::Structured(_)
    ));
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
            RecurrenceEditorState::from_rules_in(&[rule], &UTC_ZONE).picker_label(),
            label
        );
    }
}

#[test]
fn an_unsupported_state_ignores_the_mode_cycle() {
    let rules = vec![
        plain_rule(RecurrenceFrequency::Daily, 1, &[]),
        plain_rule(RecurrenceFrequency::Monthly, 1, &[]),
    ];
    let mut state = RecurrenceEditorState::from_rules_in(&rules, &UTC_ZONE);
    let before = state.clone();
    state.cycle_mode(1, date(2026, 12, 1));
    assert_eq!(state, before);
}
