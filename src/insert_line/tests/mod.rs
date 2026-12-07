use super::*;
use crate::model::instant;
use crate::model::local_time;
use crate::model::{CalendarPermissions, RecurrenceRule};
use crate::test_time::berlin;
use jiff::{
    ToSpan,
    civil::{DateTime, Time, date},
};

mod corpus;
mod phrases;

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
        calendar("antje", "Antje", true),
        calendar("familie", "Familie", true),
        calendar("verein", "Verein", true),
        calendar("daily", "Daily", true),
    ]
}

/// 2026-11-05 is a Thursday.
const DATE: Date = date(2026, 11, 5);

fn parse_on(input: &str, date: Date, calendars: &[CalendarInfo]) -> InsertLineParseResult {
    parse(
        input,
        InsertLineContext {
            date,
            zone: &berlin(),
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
fn local_range(draft: &InsertLineDraft) -> (DateTime, DateTime) {
    let EventTimeInput::Timed { start, end } = draft.time else {
        panic!("a timed draft: {draft:?}");
    };
    (
        start.to_zoned_datetime(berlin()).datetime(),
        end.to_zoned_datetime(berlin()).datetime(),
    )
}

fn local(time: &str) -> DateTime {
    local_on(DATE, time)
}

/// Gives the local date and time of `time` on `date`. `24:00` is the midnight after the date.
fn local_on(date: Date, time: &str) -> DateTime {
    if time == "24:00" {
        return date.tomorrow().unwrap().to_datetime(Time::midnight());
    }
    date.to_datetime(Time::strptime("%H:%M", time).unwrap())
}

/// The expected draft of a ready line. The time is the local start and end in Berlin on the
/// first day. Without a time, the draft is all-day over `days` days.
struct Line<'a> {
    time: Option<(&'a str, &'a str)>,
    title: &'a str,
    location: Option<&'a str>,
    notes: Option<&'a str>,
    calendar: &'a str,
    /// The days from the test date to the first day of the event.
    first_day: i64,
    /// The length of an all-day event in days.
    days: i64,
    recurrence: Vec<RecurrenceRule>,
}

impl Default for Line<'_> {
    fn default() -> Self {
        Self {
            time: None,
            title: "",
            location: None,
            notes: None,
            calendar: "work",
            first_day: 0,
            days: 1,
            recurrence: vec![],
        }
    }
}

impl Line<'_> {
    fn draft(&self) -> InsertLineDraft {
        let first_day = DATE.checked_add(self.first_day.days()).unwrap();
        let utc = |time| {
            local_time::resolve(&berlin(), local_on(first_day, time))
                .single()
                .unwrap()
                .timestamp()
        };
        let time = match self.time {
            Some((start, end)) => EventTimeInput::Timed {
                start: utc(start),
                end: utc(end),
            },
            None => EventTimeInput::AllDay {
                start_date: first_day,
                end_date_exclusive: first_day.checked_add(self.days.days()).unwrap(),
            },
        };
        InsertLineDraft {
            title: self.title.into(),
            time,
            calendar_id: self.calendar.into(),
            location: self.location.map(Into::into),
            notes: self.notes.map(Into::into),
            recurrence: self.recurrence.clone(),
        }
    }
}

/// Parses a line that must be ready and compares the whole draft.
fn assert_line(input: &str, expected: &Line<'_>) {
    assert_eq!(ready(input), expected.draft(), "{input}");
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
    assert_line(
        "14:00 Treffen mit Horst @ Ort in Kalender privat / Pulli mitbringen",
        &Line {
            time: Some(("14:00", "15:00")),
            title: "Treffen mit Horst",
            location: Some("Ort"),
            notes: Some("Pulli mitbringen"),
            calendar: "private",
            ..Line::default()
        },
    );
}

#[test]
fn a_range_with_an_hour_start_sets_the_end() {
    assert_line(
        "9-10:30 Standup in calendar work",
        &Line {
            time: Some(("09:00", "10:30")),
            title: "Standup",
            ..Line::default()
        },
    );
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
            zone: &berlin(),
            event: &config,
            calendars: &calendars,
            default_calendar_id: None,
        },
    );
    let draft = result.draft.unwrap();
    let next_day = DateTime::strptime("%Y-%m-%d %H:%M", "2026-11-06 00:15").unwrap();
    assert_eq!(local_range(&draft), (local("23:30"), next_day));
}

#[test]
fn a_timed_event_longer_than_its_repeat_is_invalid() {
    let config = EventConfig {
        default_duration_minutes: 1500,
        ..EventConfig::default()
    };
    let calendars = calendars();
    let result = parse(
        "9 Standup täglich",
        InsertLineContext {
            date: DATE,
            zone: &berlin(),
            event: &config,
            calendars: &calendars,
            default_calendar_id: None,
        },
    );
    assert_eq!(result.status, InsertLineStatus::Invalid, "{result:?}");
    assert_eq!(
        result.warnings,
        ["An event of 1500 minutes cannot repeat daily"]
    );
}

#[test]
fn a_line_without_a_time_is_an_all_day_event_on_the_date() {
    let draft = ready("Geburtstag Anna");
    assert_eq!(draft.title, "Geburtstag Anna");
    assert_eq!(
        draft.time,
        EventTimeInput::AllDay {
            start_date: DATE,
            end_date_exclusive: DATE.tomorrow().unwrap(),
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
    assert_line(
        "Lunch @Cafe Central in Kalender Work /Karte",
        &Line {
            title: "Lunch",
            location: Some("Cafe Central"),
            notes: Some("Karte"),
            ..Line::default()
        },
    );
}

#[test]
fn the_parts_can_come_in_any_order() {
    assert_line(
        "Lunch in Kalender privat @ Cafe / Karte",
        &Line {
            title: "Lunch",
            location: Some("Cafe"),
            notes: Some("Karte"),
            calendar: "private",
            ..Line::default()
        },
    );
}

#[test]
fn a_marker_inside_a_word_stays_text() {
    let draft = ready("Mail an anna@example.com wegen A/B Test");
    assert_eq!(draft.title, "Mail an anna@example.com wegen A/B Test");
    assert_eq!((draft.location, draft.notes), (None, None));
}

#[test]
fn umlauts_and_emoji_stay_whole_in_every_part() {
    assert_line(
        "08:00 Frühstück 🥐 mit Jürgen @ Café Müller in Kalender büro / 🎂 mitbringen",
        &Line {
            time: Some(("08:00", "09:00")),
            title: "Frühstück 🥐 mit Jürgen",
            location: Some("Café Müller"),
            notes: Some("🎂 mitbringen"),
            calendar: "berlin",
            ..Line::default()
        },
    );
    assert_line(
        "🎉 Party @🏠 (🎂 für Jürgen)",
        &Line {
            title: "🎉 Party",
            location: Some("🏠"),
            notes: Some("🎂 für Jürgen"),
            ..Line::default()
        },
    );
}

#[test]
fn an_unknown_calendar_is_invalid_but_keeps_the_other_parts() {
    let result = parse_on(
        "14:00 Training @ Halle in Kalender Berlin",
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
    for (input, calendar) in [
        ("Plan im Kalender WORK", "work"),
        ("Plan in calendar team", "team"),
    ] {
        assert_line(
            input,
            &Line {
                title: "Plan",
                calendar,
                ..Line::default()
            },
        );
    }
}

#[test]
fn several_matching_calendars_are_ambiguous() {
    assert_eq!(
        invalid("Plan in Kalender wor"),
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
    let result = parse_on("Plan in Kalender Work", DATE, &calendars);
    assert_eq!(
        result.warnings,
        ["Calendar “Work” is ambiguous: Work (iCloud), Work (Google)"]
    );
    let result = parse_on("Plan in Kalender wor", DATE, &calendars);
    assert_eq!(
        result.warnings,
        ["Calendar “wor” is ambiguous: Work (iCloud), Work (Google), Team Work"]
    );
}

#[test]
fn a_read_only_calendar_is_invalid() {
    assert_eq!(
        invalid("Plan in Kalender holi"),
        ["Calendar “holi” is read-only"]
    );
}

#[test]
fn a_calendar_name_can_have_several_words() {
    assert_line(
        "Plan in Kalender büro berlin",
        &Line {
            title: "Plan",
            calendar: "berlin",
            ..Line::default()
        },
    );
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
        (
            "Lunch in Kalender",
            "Add a calendar name after “in Kalender”",
        ),
        (
            "Lunch im Kalender",
            "Add a calendar name after “im Kalender”",
        ),
        ("Lunch in (Karte)", "Add a location after “in”"),
        ("Lunch ()", "Add notes inside “( )”"),
        ("Lunch ( )", "Add notes inside “( )”"),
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
    // The second calendar phrase joins the name, so the calendar search fails.
    assert_eq!(
        invalid("Lunch in Kalender work im Kalender privat"),
        ["Calendar “work im Kalender privat” was not found"]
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
    let midnight = DateTime::strptime("%Y-%m-%d %H:%M", "2026-11-06 00:00").unwrap();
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
fn a_bare_number_is_a_time_only_as_the_first_word() {
    for input in ["Raum 3", "Run 9", "Run 9 Plan"] {
        assert_line(
            input,
            &Line {
                title: input,
                ..Line::default()
            },
        );
    }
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
    let gap_day = date(2026, 3, 29);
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
    let overlap_day = date(2026, 10, 25);
    let draft = parse_on("2:30 Run", overlap_day, &calendars())
        .draft
        .unwrap();
    let EventTimeInput::Timed { start, .. } = draft.time else {
        panic!("a timed draft");
    };
    // 02:30 in summer time (UTC+2) is 00:30 UTC.
    assert_eq!(start.strftime("%H:%M").to_string(), "00:30");
}

#[test]
fn the_time_parses_in_the_zone_of_the_context() {
    let calendars = calendars();
    let result = parse(
        "12:30 Lunch",
        InsertLineContext {
            date: DATE,
            zone: &TimeZone::get("Pacific/Kiritimati").unwrap(),
            event: &EventConfig::default(),
            calendars: &calendars,
            default_calendar_id: None,
        },
    );
    let EventTimeInput::Timed { start, .. } = result.draft.unwrap().time else {
        panic!("a timed draft");
    };
    // Kiritimati is UTC+14, so 12:30 there is 22:30 UTC on the day before.
    assert_eq!(instant::rfc3339(start), "2026-11-04T22:30:00+00:00");
}

#[test]
fn a_range_can_end_at_a_day_that_a_long_gap_skips() {
    let calendars = calendars();
    let zone = TimeZone::get("Pacific/Apia").unwrap();
    // Samoa skipped all of 2011-12-30, so 24:00 on 12-29 is 2011-12-31 00:00 (UTC+14).
    let result = parse(
        "Party 20-24",
        InsertLineContext {
            date: Date::new(2011, 12, 29).unwrap(),
            zone: &zone,
            event: &EventConfig::default(),
            calendars: &calendars,
            default_calendar_id: None,
        },
    );
    assert_eq!(result.status, InsertLineStatus::Ready, "{result:?}");
    let EventTimeInput::Timed { end, .. } = result.draft.unwrap().time else {
        panic!("a timed draft");
    };
    assert_eq!(instant::rfc3339(end), "2011-12-30T10:00:00+00:00");
}

#[test]
fn a_range_can_end_at_the_midnight_of_a_dst_gap() {
    let calendars = calendars();
    let zone = crate::test_time::santiago();
    // Chile starts DST on 2026-09-06: 00:00 does not exist, so the day starts at 01:00.
    let result = parse(
        "Party 20-24",
        InsertLineContext {
            date: Date::new(2026, 9, 5).unwrap(),
            zone: &zone,
            event: Box::leak(Box::new(EventConfig::default())),
            calendars: &calendars,
            default_calendar_id: None,
        },
    );
    assert_eq!(result.status, InsertLineStatus::Ready, "{result:?}");
    let EventTimeInput::Timed { end, .. } = result.draft.unwrap().time else {
        panic!("a timed draft");
    };
    let end = end.to_zoned_datetime(zone);
    assert_eq!(
        end.datetime(),
        Date::new(2026, 9, 6).unwrap().at(1, 0, 0, 0)
    );
}
