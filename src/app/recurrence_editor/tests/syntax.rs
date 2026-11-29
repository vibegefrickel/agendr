use super::*;

#[test]
fn describes_weekly_recurrence_as_a_sentence() {
    let rule = [plain_rule(RecurrenceFrequency::Weekly, 2, &["TU", "TH"])];
    assert_eq!(
        humanize_recurrence(&rule),
        "Repeats every 2 weeks on Tuesday, Thursday"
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

#[test]
fn monthly_and_yearly_sentences_name_the_days() {
    for (frequency, interval, days, sentence) in [
        (
            RecurrenceFrequency::Monthly,
            1,
            &["-1SU"][..],
            "Repeats every month on the last Sunday",
        ),
        (
            RecurrenceFrequency::Monthly,
            2,
            &["2MO"],
            "Repeats every 2 months on the second Monday",
        ),
        (
            RecurrenceFrequency::Yearly,
            1,
            &["1FR"],
            "Repeats every year on the first Friday",
        ),
        (
            RecurrenceFrequency::Monthly,
            1,
            &["MO"],
            "Repeats every month on Monday",
        ),
        (
            RecurrenceFrequency::Monthly,
            1,
            &["5MO"],
            "Repeats every month on custom days",
        ),
        (
            RecurrenceFrequency::Yearly,
            1,
            &["-1SU", "XX"],
            "Repeats every year on custom days",
        ),
    ] {
        assert_eq!(
            humanize_recurrence(&[plain_rule(frequency, interval, days)]),
            sentence
        );
    }
}
