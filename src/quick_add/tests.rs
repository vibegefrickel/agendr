use super::*;
use chrono::Local;
fn calendars() -> Vec<CalendarInfo> {
    vec![CalendarInfo {
        id: "personal".into(),
        source_id: String::new(),
        permissions: crate::model::CalendarPermissions {
            can_create_events: true,
            ..Default::default()
        },
        title: "Personal".into(),
        account: String::new(),
        provider: String::new(),
        color: String::new(),
        is_writable: true,
        enabled: true,
    }]
}
fn ctx(calendars: &[CalendarInfo]) -> QuickAddContext<'_> {
    QuickAddContext {
        reference: ClockZone::Machine
            .with_ymd_and_hms(2026, 8, 22, 16, 0, 0)
            .single()
            .unwrap(),
        selected_date: NaiveDate::from_ymd_opt(2026, 9, 20).unwrap(),
        event: Box::leak(Box::new(EventConfig::default())),
        calendars,
    }
}
#[test]
fn parses_dates_times_languages_and_tokens() {
    let c = calendars();
    let r = parse("Lunch tomorrow 13:00 #Personal @\"Munich Office\"", ctx(&c));
    assert_eq!(r.status, QuickAddStatus::Ready);
    let draft = r.draft.unwrap();
    assert_eq!(draft.title, "Lunch");
    assert_eq!(draft.location, "Munich Office");
    assert_eq!(draft.calendar_id, "personal");
    let (start, _) = draft.time.as_timed_range().unwrap();
    assert_eq!(
        start.with_timezone(&Local).date_naive(),
        NaiveDate::from_ymd_opt(2026, 8, 23).unwrap()
    );
    assert_eq!(
        start.with_timezone(&Local).time(),
        NaiveTime::from_hms_opt(13, 0, 0).unwrap()
    );
    let gym = parse("Gym heute 19:00", ctx(&c));
    assert_eq!(
        gym.draft
            .unwrap()
            .time
            .as_timed_range()
            .unwrap()
            .0
            .with_timezone(&Local)
            .date_naive(),
        NaiveDate::from_ymd_opt(2026, 8, 22).unwrap()
    );
    let friday = parse("Meeting Freitag 10:00", ctx(&c));
    assert_eq!(
        friday
            .draft
            .unwrap()
            .time
            .as_timed_range()
            .unwrap()
            .0
            .with_timezone(&Local)
            .date_naive(),
        NaiveDate::from_ymd_opt(2026, 8, 28).unwrap()
    );
}
#[test]
fn parses_absolute_range_all_day_and_diagnostics() {
    let c = calendars();
    let r = parse("Dentist 20.09.2026 14:30", ctx(&c));
    assert_eq!(
        r.draft
            .unwrap()
            .time
            .as_timed_range()
            .unwrap()
            .0
            .with_timezone(&Local)
            .date_naive(),
        NaiveDate::from_ymd_opt(2026, 9, 20).unwrap()
    );
    let r = parse("Dinner tomorrow 18:00-20:30", ctx(&c));
    let d = r.draft.unwrap();
    assert_eq!(
        d.time
            .as_timed_range()
            .unwrap()
            .1
            .with_timezone(&Local)
            .time(),
        NaiveTime::from_hms_opt(20, 30, 0).unwrap()
    );
    assert_eq!(
        parse("Vacation morgen all-day", ctx(&c))
            .draft
            .unwrap()
            .time
            .as_all_day_range(),
        Some((
            NaiveDate::from_ymd_opt(2026, 8, 23).unwrap(),
            NaiveDate::from_ymd_opt(2026, 8, 24).unwrap(),
        ))
    );
    assert_eq!(
        parse("Lunch tomorrow 25:00", ctx(&c)).status,
        QuickAddStatus::Invalid
    );
    assert_eq!(
        parse("Meeting tomorrow 2026-09-20 10:00", ctx(&c)).status,
        QuickAddStatus::Invalid
    );
    assert_eq!(
        parse("Meeting 10:00 14:00", ctx(&c)).status,
        QuickAddStatus::Invalid
    );
    assert_eq!(
        parse("tomorrow 13:00", ctx(&c)).status,
        QuickAddStatus::Incomplete
    );
}

#[test]
fn all_day_quick_add_keeps_calendar_dates_without_timezone_conversion() {
    let calendars = calendars();
    let expected = EventTimeInput::AllDay {
        start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
    };
    let first = parse("Holiday 2026-09-10 all-day", ctx(&calendars));
    let later_context = QuickAddContext {
        reference: ClockZone::Machine
            .with_ymd_and_hms(2026, 12, 31, 23, 0, 0)
            .single()
            .unwrap(),
        ..ctx(&calendars)
    };
    let second = parse("Holiday 2026-09-10 all-day", later_context);
    assert_eq!(first.draft.unwrap().time, expected);
    assert_eq!(second.draft.unwrap().time, expected);
}

#[test]
fn rejects_relative_alerts_for_all_day_events_but_keeps_timed_alerts() {
    let c = calendars();
    let all_day = parse("Holiday all-day /alert:15m", ctx(&c));
    assert_eq!(all_day.status, QuickAddStatus::Invalid);
    assert!(all_day.draft.is_none());
    let timed = parse("Meeting tomorrow 14:00 /alert:15m", ctx(&c));
    assert_eq!(timed.status, QuickAddStatus::Ready);
    assert_eq!(timed.draft.unwrap().alarms[0].relative_seconds, Some(-900));
}

/// A writable calendar with the given ID and title.
fn calendar(id: &str, title: &str) -> CalendarInfo {
    CalendarInfo {
        id: id.into(),
        title: title.into(),
        ..calendars().remove(0)
    }
}

/// The local start of a ready draft.
fn local_start(result: QuickAddParseResult) -> NaiveDateTime {
    let draft = result.draft.unwrap();
    draft
        .time
        .as_timed_range()
        .unwrap()
        .0
        .with_timezone(&Local)
        .naive_local()
}

/// Asserts that `input` is invalid and gives the expected warning.
fn assert_invalid(input: &str, warning: &str) {
    let c = calendars();
    let result = parse(input, ctx(&c));
    assert_eq!(result.status, QuickAddStatus::Invalid, "{input}");
    assert!(result.draft.is_none(), "{input}");
    assert_eq!(result.warnings, vec![warning.to_owned()], "{input}");
}

#[test]
fn a_word_with_a_colon_that_is_no_time_stays_in_the_title() {
    let c = calendars();
    let result = parse("Call re: budget tomorrow 10:00", ctx(&c));
    assert_eq!(result.warnings, Vec::<String>::new());
    let draft = result.draft.expect("a title word with a colon is no time");
    assert_eq!(draft.title, "Call re: budget");
    assert_invalid("Shift 9:3x", "Invalid time: 9:3x");
}

#[test]
fn a_negative_alert_count_is_invalid() {
    assert_invalid("Call tomorrow 10:00 /alert:-5m", "Invalid alert value");
}

#[test]
fn alert_units_are_minutes_hours_and_days_before_the_start() {
    let c = calendars();
    for (token, seconds) in [
        ("/alert:0m", 0),
        ("/alert:2h", -7200),
        ("/alert:1d", -86400),
    ] {
        let result = parse(&format!("Call tomorrow 10:00 {token}"), ctx(&c));
        assert_eq!(
            result.draft.unwrap().alarms[0].relative_seconds,
            Some(seconds),
            "{token}"
        );
    }
}

#[test]
fn alert_with_a_non_ascii_unit_is_invalid_instead_of_a_panic() {
    for token in ["/alert:5ü", "/alert:🔔", "/alert:1ｍ"] {
        assert_invalid(&format!("Call {token}"), "Invalid alert value");
    }
}

#[test]
fn alert_that_overflows_the_seconds_is_invalid() {
    assert_invalid("Call /alert:9223372036854775807d", "Invalid alert value");
    assert_invalid("Call /alert:-9223372036854775808m", "Invalid alert value");
}

#[test]
fn alert_without_a_count_or_a_unit_is_invalid() {
    for token in [
        "/alert:",
        "/alert:m",
        "/alert:15",
        "/alert:15w",
        "/alert:1.5h",
    ] {
        assert_invalid(&format!("Call {token}"), "Invalid alert value");
    }
}

#[test]
fn repeat_accepts_the_four_frequencies_in_any_case() {
    let c = calendars();
    for (value, frequency) in [
        ("daily", RecurrenceFrequency::Daily),
        ("WEEKLY", RecurrenceFrequency::Weekly),
        ("Monthly", RecurrenceFrequency::Monthly),
        ("yearly", RecurrenceFrequency::Yearly),
    ] {
        let result = parse(&format!("Standup /repeat:{value}"), ctx(&c));
        let rule = &result.draft.unwrap().recurrence[0];
        assert_eq!(rule.frequency, frequency, "{value}");
        assert_eq!(rule.interval, 1);
    }
    assert_invalid("Standup /repeat:hourly", "Unsupported repeat value");
}

#[test]
fn weekly_repeat_takes_the_weekday_of_the_typed_start_date() {
    let c = calendars();
    // The selected date 2026-09-20 is a Sunday. "friday" gives Friday 2026-08-28.
    let draft = parse("Standup friday 9:00 /repeat:weekly", ctx(&c))
        .draft
        .unwrap();
    assert_eq!(draft.recurrence[0].days_of_week, ["FR"]);
}

#[test]
fn calendar_token_matches_one_title_without_ascii_case() {
    let c = vec![calendar("work", "Team Büro"), calendar("home", "Zuhause")];
    let result = parse("Planung #\"team büro\"", ctx(&c));
    assert_eq!(result.draft.unwrap().calendar_id, "work");
    let result = parse("Planung #zuhause", ctx(&c));
    assert_eq!(result.draft.unwrap().calendar_id, "home");
    assert!(
        result
            .recognized_tokens
            .contains(&"calendar:zuhause".to_owned())
    );
}

#[test]
fn calendar_token_reports_a_missing_or_an_ambiguous_title() {
    assert_invalid("Planung #Arbeit", "Calendar was not found");
    let c = vec![calendar("a", "Work"), calendar("b", "WORK")];
    let result = parse("Planung #work", ctx(&c));
    assert_eq!(result.status, QuickAddStatus::Ambiguous);
    assert_eq!(
        result.warnings,
        vec!["Calendar “work” is ambiguous".to_owned()]
    );
}

#[test]
fn without_a_writable_calendar_nothing_is_ready() {
    let mut read_only = calendar("feed", "Feiertage");
    read_only.permissions.can_create_events = false;
    let c = vec![read_only];
    let result = parse("Party tomorrow 20:00", ctx(&c));
    assert_eq!(result.status, QuickAddStatus::Invalid);
    assert_eq!(
        result.warnings,
        vec!["No writable calendar is available".to_owned()]
    );
    assert_eq!(parse("Party", ctx(&[])).status, QuickAddStatus::Invalid);
}

#[test]
fn location_token_must_not_be_empty() {
    assert_invalid("Lunch @", "Location is empty");
    assert_invalid("Lunch @\"\"", "Location is empty");
}

#[test]
fn title_keeps_umlauts_and_emoji_and_single_spaces() {
    let c = calendars();
    let result = parse("  Grüße   an  Jürgen 🎂  tomorrow  ", ctx(&c));
    assert_eq!(result.status, QuickAddStatus::Ready);
    assert_eq!(result.draft.unwrap().title, "Grüße an Jürgen 🎂");
    let empty = parse("", ctx(&c));
    assert_eq!(empty.status, QuickAddStatus::Incomplete);
    assert_eq!(empty.warnings, vec!["Add an event title".to_owned()]);
}

#[test]
fn unterminated_quote_takes_the_rest_of_the_input() {
    let c = calendars();
    let result = parse("Lunch @\"Café am Markt 10:00", ctx(&c));
    assert_eq!(
        result.recognized_tokens,
        vec!["location:Café am Markt 10:00".to_owned()]
    );
    let draft = result.draft.unwrap();
    assert_eq!(draft.title, "Lunch");
    assert_eq!(draft.location, "Café am Markt 10:00");
}

#[test]
fn each_second_date_word_is_a_conflict() {
    for input in [
        "Trip 2026-09-01 01.09.2026",
        "Trip today tomorrow",
        "Trip monday friday",
        "Trip 2026-09-01 montag",
    ] {
        assert_invalid(input, "Conflicting dates");
    }
}

#[test]
fn relative_and_weekday_dates_count_from_the_reference_day() {
    let c = calendars();
    // The reference is Saturday 2026-08-22.
    for (word, day) in [
        ("yesterday", 21),
        ("Sonntag", 23),
        ("sat", 29),
        ("Samstag", 29),
        ("mon", 24),
    ] {
        let start = local_start(parse(&format!("Run {word} 07:00"), ctx(&c)));
        assert_eq!(
            start.date(),
            NaiveDate::from_ymd_opt(2026, 8, day).unwrap(),
            "{word}"
        );
    }
}

#[test]
fn time_range_must_end_after_its_start_and_stay_alone() {
    assert_invalid("Shift 22:00-06:00", "End time must be after start time");
    assert_invalid("Shift 10:00-10:00", "End time must be after start time");
    assert_invalid("Shift 08:00-09:00 10:00-11:00", "Conflicting times");
    assert_invalid("Shift 08:00-9x", "Invalid time: 08:00-9x");
    assert_invalid("Shift 24:00", "Invalid time: 24:00");
}

#[test]
fn time_range_accepts_an_en_dash() {
    let c = calendars();
    let draft = parse("Shift tomorrow 08:00–09:15", ctx(&c)).draft.unwrap();
    let (start, end) = draft.time.as_timed_range().unwrap();
    assert_eq!(end - start, Duration::minutes(75));
}

#[test]
fn missing_time_uses_the_configured_start_and_duration_on_the_selected_date() {
    let c = calendars();
    let event = EventConfig {
        default_start_time: "07:45".into(),
        default_duration_minutes: 30,
        ..EventConfig::default()
    };
    let context = QuickAddContext {
        event: &event,
        ..ctx(&c)
    };
    let draft = parse("Yoga", context).draft.unwrap();
    let (start, end) = draft.time.as_timed_range().unwrap();
    assert_eq!(
        start.with_timezone(&Local).naive_local(),
        NaiveDate::from_ymd_opt(2026, 9, 20)
            .unwrap()
            .and_hms_opt(7, 45, 0)
            .unwrap()
    );
    assert_eq!(end - start, Duration::minutes(30));
}

#[test]
fn invalid_configured_start_falls_back_to_nine_oclock() {
    let c = calendars();
    let event = EventConfig {
        default_start_time: "neun".into(),
        ..EventConfig::default()
    };
    let context = QuickAddContext {
        event: &event,
        ..ctx(&c)
    };
    assert_eq!(
        local_start(parse("Yoga", context)).time(),
        NaiveTime::from_hms_opt(9, 0, 0).unwrap()
    );
}

#[test]
fn all_day_words_in_three_spellings_give_one_calendar_day() {
    let c = calendars();
    for word in ["ALL-DAY", "allday", "ganztägig"] {
        let draft = parse(&format!("Urlaub {word}"), ctx(&c)).draft.unwrap();
        assert_eq!(
            draft.time.as_all_day_range(),
            Some((
                NaiveDate::from_ymd_opt(2026, 9, 20).unwrap(),
                NaiveDate::from_ymd_opt(2026, 9, 21).unwrap(),
            )),
            "{word}"
        );
    }
}

#[test]
fn all_day_on_the_last_representable_date_is_out_of_range() {
    let c = calendars();
    let context = QuickAddContext {
        selected_date: NaiveDate::MAX,
        ..ctx(&c)
    };
    let result = parse("Ende all-day", context);
    assert_eq!(result.status, QuickAddStatus::Invalid);
    assert_eq!(
        result.warnings,
        vec!["All-day end date is out of range".to_owned()]
    );
}
