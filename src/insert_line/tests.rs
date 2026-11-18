use super::*;
use crate::model::{CalendarPermissions, EventTimeInput};
use chrono::NaiveDateTime;
use chrono_tz::Europe::Berlin;

fn calendar(id: &str, title: &str, can_create_events: bool) -> CalendarInfo {
    CalendarInfo {
        id: id.into(),
        source_id: String::new(),
        permissions: CalendarPermissions {
            can_create_events,
            ..Default::default()
        },
        title: title.into(),
        account: String::new(),
        provider: String::new(),
        color: String::new(),
        is_writable: can_create_events,
        enabled: true,
        is_default: false,
    }
}

/// The read-only calendar comes first, so that the default skips it.
fn calendars() -> Vec<CalendarInfo> {
    vec![
        calendar("holidays", "Holidays", false),
        calendar("work", "Work", true),
        calendar("team", "Team Work", true),
        calendar("private", "Privat", true),
        calendar("berlin", "Büro Berlin", true),
    ]
}

/// 2026-11-05 is a Thursday.
const DATE: NaiveDate = match NaiveDate::from_ymd_opt(2026, 11, 5) {
    Some(date) => date,
    None => panic!("the test date must be valid"),
};

fn parse_on(input: &str, date: NaiveDate, calendars: &[CalendarInfo]) -> InsertLineParseResult {
    parse(
        input,
        InsertLineContext {
            date,
            zone: ClockZone::Named(Berlin),
            event: Box::leak(Box::new(EventConfig::default())),
            calendars,
            default_calendar_id: None,
        },
    )
}

fn parse_line(input: &str) -> InsertLineParseResult {
    parse_on(input, DATE, &calendars())
}

/// Gives the draft of a line that must be ready.
fn ready(input: &str) -> InsertLineDraft {
    let result = parse_line(input);
    assert_eq!(
        result.status,
        InsertLineStatus::Ready,
        "{input}: {result:?}"
    );
    assert!(result.warnings.is_empty());
    result.draft.expect("a ready line has a draft")
}

/// The local start and end of a timed draft, in Berlin.
fn local_range(draft: &InsertLineDraft) -> (NaiveDateTime, NaiveDateTime) {
    let EventTimeInput::Timed { start, end } = draft.time else {
        panic!("a timed draft: {draft:?}");
    };
    (
        start.with_timezone(&Berlin).naive_local(),
        end.with_timezone(&Berlin).naive_local(),
    )
}

fn local(time: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(&format!("2026-11-05 {time}"), "%Y-%m-%d %H:%M").unwrap()
}

fn invalid(input: &str) -> Vec<String> {
    let result = parse_line(input);
    assert_eq!(
        result.status,
        InsertLineStatus::Invalid,
        "{input}: {result:?}"
    );
    result.warnings
}

#[test]
fn a_full_line_fills_every_part() {
    let draft = ready("14:00 Treffen mit Horst @ Ort / Pulli mitbringen IN privat");
    assert_eq!(draft.title, "Treffen mit Horst");
    assert_eq!(draft.location.as_deref(), Some("Ort"));
    assert_eq!(draft.notes.as_deref(), Some("Pulli mitbringen"));
    assert_eq!(draft.calendar_id, "private");
    assert_eq!(local_range(&draft), (local("14:00"), local("15:00")));
}

#[test]
fn a_range_with_an_hour_start_sets_the_end() {
    let draft = ready("9-10:30 Standup IN work");
    assert_eq!(draft.title, "Standup");
    assert_eq!(draft.calendar_id, "work");
    assert_eq!(local_range(&draft), (local("09:00"), local("10:30")));
}

#[test]
fn every_time_shape_parses() {
    for (input, start, end) in [
        ("9 Run", "09:00", "10:00"),
        ("09 Run", "09:00", "10:00"),
        ("9:15 Run", "09:15", "10:15"),
        ("09:15 Run", "09:15", "10:15"),
        ("14-16 Run", "14:00", "16:00"),
        ("9:30–11 Run", "09:30", "11:00"),
        ("0:00-23:59 Run", "00:00", "23:59"),
    ] {
        let draft = ready(input);
        assert_eq!(draft.title, "Run", "{input}");
        assert_eq!(local_range(&draft), (local(start), local(end)), "{input}");
    }
}

#[test]
fn a_start_without_an_end_uses_the_default_duration() {
    let config = EventConfig {
        default_duration_minutes: 45,
        ..EventConfig::default()
    };
    let calendars = calendars();
    let result = parse(
        "23:30 Late call",
        InsertLineContext {
            date: DATE,
            zone: ClockZone::Named(Berlin),
            event: &config,
            calendars: &calendars,
            default_calendar_id: None,
        },
    );
    let draft = result.draft.unwrap();
    let next_day = NaiveDateTime::parse_from_str("2026-11-06 00:15", "%Y-%m-%d %H:%M").unwrap();
    assert_eq!(local_range(&draft), (local("23:30"), next_day));
}

#[test]
fn a_line_without_a_time_is_an_all_day_event_on_the_date() {
    let draft = ready("Geburtstag Anna");
    assert_eq!(draft.title, "Geburtstag Anna");
    assert_eq!(
        draft.time,
        EventTimeInput::AllDay {
            start_date: DATE,
            end_date_exclusive: DATE.succ_opt().unwrap(),
        }
    );
    assert_eq!(
        draft.calendar_id, "work",
        "the first calendar that takes events"
    );
    assert_eq!((draft.location, draft.notes), (None, None));
}

#[test]
fn a_location_and_notes_without_a_calendar_parse() {
    let draft = ready("Lunch @ Cafe");
    assert_eq!(draft.title, "Lunch");
    assert_eq!(draft.location.as_deref(), Some("Cafe"));
    let draft = ready("16:30 Zahnarzt / Karte mitnehmen");
    assert_eq!(draft.title, "Zahnarzt");
    assert_eq!(draft.notes.as_deref(), Some("Karte mitnehmen"));
    assert_eq!(local_range(&draft), (local("16:30"), local("17:30")));
}

#[test]
fn a_marker_at_the_start_of_a_word_opens_its_part() {
    let draft = ready("Lunch @Cafe Central /Karte IN Work");
    assert_eq!(draft.location.as_deref(), Some("Cafe Central"));
    assert_eq!(draft.notes.as_deref(), Some("Karte"));
    assert_eq!(draft.calendar_id, "work");
}

#[test]
fn the_parts_can_come_in_any_order() {
    let draft = ready("Lunch IN privat / Karte @ Cafe");
    assert_eq!(draft.title, "Lunch");
    assert_eq!(draft.calendar_id, "private");
    assert_eq!(draft.notes.as_deref(), Some("Karte"));
    assert_eq!(draft.location.as_deref(), Some("Cafe"));
}

#[test]
fn a_marker_inside_a_word_stays_text() {
    let draft = ready("Mail an anna@example.com wegen A/B Test");
    assert_eq!(draft.title, "Mail an anna@example.com wegen A/B Test");
    assert_eq!((draft.location, draft.notes), (None, None));
}

#[test]
fn umlauts_and_emoji_stay_whole_in_every_part() {
    let draft = ready("08:00 Frühstück 🥐 mit Jürgen @ Café Müller / 🎂 mitbringen IN büro");
    assert_eq!(draft.title, "Frühstück 🥐 mit Jürgen");
    assert_eq!(draft.location.as_deref(), Some("Café Müller"));
    assert_eq!(draft.notes.as_deref(), Some("🎂 mitbringen"));
    assert_eq!(draft.calendar_id, "berlin");
    let draft = ready("🎉 Party @🏠");
    assert_eq!(draft.title, "🎉 Party");
    assert_eq!(draft.location.as_deref(), Some("🏠"));
}

#[test]
fn in_inside_a_word_stays_in_the_title() {
    let draft = ready("Training Berlin Inline");
    assert_eq!(draft.title, "Training Berlin Inline");
    assert_eq!(draft.calendar_id, "work");
}

#[test]
fn uppercase_in_as_a_word_selects_a_matching_calendar() {
    let draft = ready("Training IN Berlin");
    assert_eq!(draft.title, "Training");
    assert_eq!(draft.calendar_id, "berlin");
}

#[test]
fn lowercase_in_stays_text_in_every_part() {
    let draft = ready("14:00 Training in Berlin @ Cafe in Mitte / Pulli in der Tasche");
    assert_eq!(draft.title, "Training in Berlin");
    assert_eq!(draft.location.as_deref(), Some("Cafe in Mitte"));
    assert_eq!(draft.notes.as_deref(), Some("Pulli in der Tasche"));
    assert_eq!(draft.calendar_id, "work");
    for input in ["Lunch in", "In Berlin", "Lunch In Berlin"] {
        let draft = ready(input);
        assert_eq!(draft.title, input);
        assert_eq!(draft.calendar_id, "work", "{input}");
    }
}

#[test]
fn an_unknown_calendar_is_invalid_but_keeps_the_other_parts() {
    let result = parse_on(
        "14:00 Training @ Halle IN Berlin",
        DATE,
        &[calendar("work", "Work", true)],
    );
    assert_eq!(result.status, InsertLineStatus::Invalid);
    assert_eq!(result.warnings, ["Calendar “Berlin” was not found"]);
    let draft = result.draft.expect("the time resolves, so the draft stays");
    assert_eq!(draft.title, "Training");
    assert_eq!(draft.location.as_deref(), Some("Halle"));
    assert_eq!(draft.calendar_id, "");
    assert_eq!(local_range(&draft), (local("14:00"), local("15:00")));
}

#[test]
fn an_exact_calendar_title_wins_over_a_substring() {
    assert_eq!(ready("Plan IN WORK").calendar_id, "work");
    assert_eq!(ready("Plan IN team").calendar_id, "team");
}

#[test]
fn several_matching_calendars_are_ambiguous() {
    assert_eq!(
        invalid("Plan IN wor"),
        ["Calendar “wor” is ambiguous: Work, Team Work"]
    );
}

#[test]
fn an_ambiguous_title_names_the_account_of_each_calendar() {
    let in_account = |id: &str, title: &str, account: &str| CalendarInfo {
        account: account.into(),
        ..calendar(id, title, true)
    };
    let calendars = [
        in_account("icloud", "Work", "iCloud"),
        in_account("google", "Work", "Google"),
        in_account("team", "Team Work", "Google"),
    ];
    let result = parse_on("Plan IN Work", DATE, &calendars);
    assert_eq!(
        result.warnings,
        ["Calendar “Work” is ambiguous: Work (iCloud), Work (Google)"]
    );
    let result = parse_on("Plan IN wor", DATE, &calendars);
    assert_eq!(
        result.warnings,
        ["Calendar “wor” is ambiguous: Work (iCloud), Work (Google), Team Work"]
    );
}

#[test]
fn a_read_only_calendar_is_invalid() {
    assert_eq!(invalid("Plan IN holi"), ["Calendar “holi” is read-only"]);
}

#[test]
fn a_calendar_name_can_have_several_words() {
    assert_eq!(ready("Plan IN büro berlin").calendar_id, "berlin");
}

#[test]
fn no_calendar_that_takes_events_is_invalid() {
    let result = parse_on("Plan", DATE, &[calendar("holidays", "Holidays", false)]);
    assert_eq!(result.status, InsertLineStatus::Invalid);
    assert_eq!(result.warnings, ["No calendar takes new events"]);
}

#[test]
fn an_empty_title_is_incomplete_but_keeps_its_draft() {
    for input in ["", "14:00", "@ Cafe", "  "] {
        let result = parse_line(input);
        assert_eq!(result.status, InsertLineStatus::Incomplete, "{input:?}");
        assert_eq!(result.warnings, ["Add an event title"], "{input:?}");
        assert_eq!(result.draft.unwrap().title, "");
    }
}

#[test]
fn a_marker_without_text_is_incomplete() {
    for (input, warning) in [
        ("Lunch @", "Add a location after “@”"),
        ("Lunch /", "Add notes after “/”"),
        ("Lunch IN", "Add a calendar name after “IN”"),
    ] {
        let result = parse_line(input);
        assert_eq!(result.status, InsertLineStatus::Incomplete, "{input}");
        assert_eq!(result.warnings, [warning], "{input}");
    }
}

#[test]
fn a_later_marker_of_a_started_part_stays_text() {
    let draft = ready("Packen / Pulli / Hose mitbringen");
    assert_eq!(draft.notes.as_deref(), Some("Pulli / Hose mitbringen"));
    let draft = ready("Lunch @ Cafe @ Bar / Karte @Tisch");
    assert_eq!(draft.location.as_deref(), Some("Cafe @ Bar"));
    assert_eq!(draft.notes.as_deref(), Some("Karte @Tisch"));
    // The second IN joins the name, so the calendar search fails.
    assert_eq!(
        invalid("Lunch IN work IN privat"),
        ["Calendar “work IN privat” was not found"]
    );
}

#[test]
fn an_error_comes_before_a_missing_part() {
    let result = parse_line("25:00 @");
    assert_eq!(result.status, InsertLineStatus::Invalid);
    assert_eq!(
        result.warnings,
        [
            "“25:00” is not a valid time",
            "Add an event title",
            "Add a location after “@”"
        ]
    );
}

#[test]
fn an_impossible_time_is_invalid() {
    assert_eq!(invalid("25:00 Run"), ["“25:00” is not a valid time"]);
    assert_eq!(invalid("9:60 Run"), ["“9:60” is not a valid time"]);
    assert_eq!(invalid("9-25 Run"), ["“25” is not a valid time"]);
    assert_eq!(invalid("24 Run"), ["“24” is not a valid time"]);
    assert_eq!(invalid("22-24:30 Run"), ["“24:30” is not a valid time"]);
}

#[test]
fn a_range_can_end_at_midnight() {
    let midnight = NaiveDateTime::parse_from_str("2026-11-06 00:00", "%Y-%m-%d %H:%M").unwrap();
    for input in ["22-24 Party", "22:00-24:00 Party"] {
        assert_eq!(
            local_range(&ready(input)),
            (local("22:00"), midnight),
            "{input}"
        );
    }
    assert_eq!(
        invalid("22-0 Party"),
        ["The end “0” is not after the start “22”"]
    );
}

#[test]
fn a_word_with_another_shape_is_no_time() {
    for input in [
        "2026 Plan",
        "9:5 Plan",
        "123 Plan",
        "9h Plan",
        "9- Plan",
        "-9 Plan",
    ] {
        let draft = ready(input);
        assert_eq!(draft.title, input, "{input}");
        assert!(
            matches!(draft.time, EventTimeInput::AllDay { .. }),
            "{input}"
        );
    }
}

#[test]
fn only_the_first_word_is_a_time() {
    let draft = ready("Run 9-10");
    assert_eq!(draft.title, "Run 9-10");
    assert!(matches!(draft.time, EventTimeInput::AllDay { .. }));
}

#[test]
fn a_range_end_before_or_at_the_start_is_invalid() {
    assert_eq!(
        invalid("14-13 Run"),
        ["The end “13” is not after the start “14”"]
    );
    assert_eq!(
        invalid("9:00-9:00 Run"),
        ["The end “9:00” is not after the start “9:00”"]
    );
}

#[test]
fn a_time_in_the_dst_gap_is_invalid() {
    let gap_day = NaiveDate::from_ymd_opt(2026, 3, 29).unwrap();
    let warning = "“2:30” does not exist on Sun 29 Mar 2026 in this time zone";
    let result = parse_on("2:30 Run", gap_day, &calendars());
    assert_eq!(result.status, InsertLineStatus::Invalid);
    assert_eq!(result.warnings, [warning]);
    assert_eq!(result.draft, None);
    let result = parse_on("1-2:30 Run", gap_day, &calendars());
    assert_eq!(result.warnings, [warning]);
}

#[test]
fn a_time_in_the_dst_overlap_takes_the_earlier_instant() {
    let overlap_day = NaiveDate::from_ymd_opt(2026, 10, 25).unwrap();
    let draft = parse_on("2:30 Run", overlap_day, &calendars())
        .draft
        .unwrap();
    let EventTimeInput::Timed { start, .. } = draft.time else {
        panic!("a timed draft");
    };
    // 02:30 in summer time (UTC+2) is 00:30 UTC.
    assert_eq!(start.format("%H:%M").to_string(), "00:30");
}

#[test]
fn the_time_parses_in_the_zone_of_the_context() {
    let calendars = calendars();
    let result = parse(
        "12:30 Lunch",
        InsertLineContext {
            date: DATE,
            zone: ClockZone::Named(chrono_tz::Pacific::Kiritimati),
            event: &EventConfig::default(),
            calendars: &calendars,
            default_calendar_id: None,
        },
    );
    let EventTimeInput::Timed { start, .. } = result.draft.unwrap().time else {
        panic!("a timed draft");
    };
    // Kiritimati is UTC+14, so 12:30 there is 22:30 UTC on the day before.
    assert_eq!(start.to_rfc3339(), "2026-11-04T22:30:00+00:00");
}
