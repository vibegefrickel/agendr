use super::*;

#[test]
fn parses_native_recurrence_description() {
    let rule = parse_recurrence("weekly:2:TU,TH").unwrap().remove(0);
    assert_eq!(rule.frequency, RecurrenceFrequency::Weekly);
    assert_eq!(rule.interval, 2);
    assert_eq!(rule.days_of_week, ["TU", "TH"]);
}

#[test]
fn describes_weekly_recurrence_as_a_sentence() {
    let rule = parse_recurrence("weekly:2:TU,TH").unwrap();
    assert_eq!(
        humanize_recurrence(&rule),
        "Repeats every 2 weeks on Tuesday, Thursday"
    );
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
