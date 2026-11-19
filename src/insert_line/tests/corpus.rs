//! A table-driven corpus for the whole insert line parser. All names, places and calendars are
//! invented. Each row gives the full draft or the full problem.

use super::{InsertLineStatus, Line, assert_line, parse_line, ready};
use crate::model::{RecurrenceFrequency, RecurrenceRule};

/// One expected draft: the time as `HH:MM-HH:MM` or `""` for all-day, the title, the location,
/// the notes and the calendar ID. An empty location or empty notes means none.
type Draft<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str);

/// One line that is not ready: the input, the status, the warnings and the draft. The draft is
/// `None` when the time does not resolve.
type Problem<'a> = (&'a str, InsertLineStatus, &'a [&'a str], Option<Draft<'a>>);

/// Turns a compact row into the `Line` of the shared helpers.
fn line((time, title, location, notes, calendar): Draft<'_>) -> Line<'_> {
    Line {
        time: time.split_once('-'),
        title,
        location: (!location.is_empty()).then_some(location),
        notes: (!notes.is_empty()).then_some(notes),
        calendar,
        ..Line::default()
    }
}

/// Checks rows that must be ready, with the whole draft.
fn ready_rows(rows: &[(&str, Draft<'_>)]) {
    for &(input, draft) in rows {
        assert_line(input, &line(draft));
    }
}

/// Checks rows that must not be ready, with the status, the warnings and the whole draft.
fn problem_rows(rows: &[Problem<'_>]) {
    for &(input, status, warnings, draft) in rows {
        let result = parse_line(input);
        assert_eq!(result.status, status, "{input:?}");
        assert_eq!(result.warnings, warnings, "{input:?}");
        assert_eq!(
            result.draft,
            draft.map(|draft| line(draft).draft()),
            "{input:?}"
        );
    }
}

const INVALID: InsertLineStatus = InsertLineStatus::Invalid;
const INCOMPLETE: InsertLineStatus = InsertLineStatus::Incomplete;

#[test]
fn time_shapes_at_the_start() {
    ready_rows(&[
        ("9 Lauf", ("09:00-10:00", "Lauf", "", "", "work")),
        ("09 Lauf", ("09:00-10:00", "Lauf", "", "", "work")),
        ("9:30 Lauf", ("09:30-10:30", "Lauf", "", "", "work")),
        ("09:30 Lauf", ("09:30-10:30", "Lauf", "", "", "work")),
        ("9-10:30 Lauf", ("09:00-10:30", "Lauf", "", "", "work")),
        ("14-16 Lauf", ("14:00-16:00", "Lauf", "", "", "work")),
        ("9:30–11 Lauf", ("09:30-11:00", "Lauf", "", "", "work")),
        ("22-24 Lauf", ("22:00-24:00", "Lauf", "", "", "work")),
        ("22:00-24:00 Lauf", ("22:00-24:00", "Lauf", "", "", "work")),
        ("0:00 Lauf", ("00:00-01:00", "Lauf", "", "", "work")),
        ("0:00-23:59 Lauf", ("00:00-23:59", "Lauf", "", "", "work")),
        ("23:00-23:59 Lauf", ("23:00-23:59", "Lauf", "", "", "work")),
        ("Lauf 14-16", ("14:00-16:00", "Lauf", "", "", "work")),
        ("2026 Lauf", ("", "2026 Lauf", "", "", "work")),
    ]);
    problem_rows(&[
        ("25 Lauf", INVALID, &["“25” is not a valid time"], None),
        ("9:60 Lauf", INVALID, &["“9:60” is not a valid time"], None),
        ("24 Lauf", INVALID, &["“24” is not a valid time"], None),
        (
            "22-24:30 Lauf",
            INVALID,
            &["“24:30” is not a valid time"],
            None,
        ),
        (
            "14-12 Lauf",
            INVALID,
            &["The end “12” is not after the start “14”"],
            None,
        ),
        (
            "9-9 Lauf",
            INVALID,
            &["The end “9” is not after the start “9”"],
            None,
        ),
    ]);
}

#[test]
fn german_time_phrases() {
    ready_rows(&[
        ("Arzt um 9", ("09:00-10:00", "Arzt", "", "", "work")),
        ("Arzt um 09:30", ("09:30-10:30", "Arzt", "", "", "work")),
        ("Arzt 9 Uhr", ("09:00-10:00", "Arzt", "", "", "work")),
        ("Arzt 09:30 Uhr", ("09:30-10:30", "Arzt", "", "", "work")),
        ("Arzt 9:30", ("09:30-10:30", "Arzt", "", "", "work")),
        (
            "Essen von 12 bis 14",
            ("12:00-14:00", "Essen", "", "", "work"),
        ),
        (
            "Essen von 12:30 bis 14",
            ("12:30-14:00", "Essen", "", "", "work"),
        ),
        (
            "Essen von 12 Uhr bis 14 Uhr",
            ("12:00-14:00", "Essen", "", "", "work"),
        ),
        (
            "Essen 12 Uhr bis 14 Uhr",
            ("12:00-14:00", "Essen", "", "", "work"),
        ),
        (
            "Essen 12:00 bis 14:00",
            ("12:00-14:00", "Essen", "", "", "work"),
        ),
        ("Essen um 12 Uhr", ("12:00-13:00", "Essen", "", "", "work")),
        (
            "Essen um 12 bis 14",
            ("12:00-14:00", "Essen", "", "", "work"),
        ),
        ("Essen 12 - 14", ("12:00-14:00", "Essen", "", "", "work")),
        (
            "Essen 12:00 bis 14",
            ("12:00-14:00", "Essen", "", "", "work"),
        ),
        (
            "Essen 12 bis 14:00",
            ("12:00-14:00", "Essen", "", "", "work"),
        ),
        (
            "12 bis 14 Meeting",
            ("12:00-14:00", "Meeting", "", "", "work"),
        ),
        (
            "3 bis 4 Seiten lesen",
            ("03:00-04:00", "Seiten lesen", "", "", "work"),
        ),
        ("2 to 3 bottles", ("02:00-03:00", "bottles", "", "", "work")),
        (
            "Geschenk von 3 Kollegen",
            ("", "Geschenk von 3 Kollegen", "", "", "work"),
        ),
        (
            "Lesen 3 bis 4 Seiten",
            ("", "Lesen 3 bis 4 Seiten", "", "", "work"),
        ),
        ("Tisch für 4", ("", "Tisch für 4", "", "", "work")),
        ("Seite 3", ("", "Seite 3", "", "", "work")),
        (
            "Treffen um die Ecke",
            ("", "Treffen um die Ecke", "", "", "work"),
        ),
        ("Essen bis 14", ("", "Essen bis 14", "", "", "work")),
    ]);
    problem_rows(&[
        ("Essen um 25", INVALID, &["“25” is not a valid time"], None),
        (
            "Essen von 14 bis 13",
            INVALID,
            &["The end “13” is not after the start “14”"],
            None,
        ),
    ]);
}

#[test]
fn english_time_phrases() {
    ready_rows(&[
        ("Call at 9", ("09:00-10:00", "Call", "", "", "work")),
        ("Call at 09:30", ("09:30-10:30", "Call", "", "", "work")),
        (
            "Lunch from 12 to 14",
            ("12:00-14:00", "Lunch", "", "", "work"),
        ),
        (
            "Lunch from 12:30 to 14",
            ("12:30-14:00", "Lunch", "", "", "work"),
        ),
        (
            "Lunch 12:00 to 14:00",
            ("12:00-14:00", "Lunch", "", "", "work"),
        ),
        (
            "Lunch at 12 to 14",
            ("12:00-14:00", "Lunch", "", "", "work"),
        ),
        (
            "Party from 22 to 24",
            ("22:00-24:00", "Party", "", "", "work"),
        ),
        ("Lunch from 12", ("", "Lunch from 12", "", "", "work")),
        (
            "Bring 2 to 3 bottles",
            ("", "Bring 2 to 3 bottles", "", "", "work"),
        ),
        (
            "Book a table for 4",
            ("", "Book a table for 4", "", "", "work"),
        ),
        ("Read page 3", ("", "Read page 3", "", "", "work")),
        (
            "Talk to 5 friends",
            ("", "Talk to 5 friends", "", "", "work"),
        ),
        ("Meet at the gate", ("", "Meet", "the gate", "", "work")),
    ]);
}

#[test]
fn locations() {
    ready_rows(&[
        (
            "Kaffee im Cafe Nord",
            ("", "Kaffee", "Cafe Nord", "", "work"),
        ),
        (
            "Kaffee in Cafe Nord",
            ("", "Kaffee", "Cafe Nord", "", "work"),
        ),
        ("Kaffee bei Mia", ("", "Kaffee", "Mia", "", "work")),
        (
            "Coffee at Cafe Nord",
            ("", "Coffee", "Cafe Nord", "", "work"),
        ),
        (
            "Kaffee @ Cafe Nord",
            ("", "Kaffee", "Cafe Nord", "", "work"),
        ),
        ("Kaffee @Cafe Nord", ("", "Kaffee", "Cafe Nord", "", "work")),
        (
            "Treffen im Cafe Nord mit Mia",
            ("", "Treffen mit Mia", "Cafe Nord", "", "work"),
        ),
        (
            "Meeting at Cafe Nord with Ben and Lea",
            ("", "Meeting with Ben and Lea", "Cafe Nord", "", "work"),
        ),
        (
            "Kaffee @ Cafe Nord mit Tom",
            ("", "Kaffee mit Tom", "Cafe Nord", "", "work"),
        ),
        ("Probe in Raum 3", ("", "Probe", "Raum 3", "", "work")),
        (
            "Termin bei Dr. Muster in der Praxis Musterstraße",
            (
                "",
                "Termin",
                "Dr. Muster in der Praxis Musterstraße",
                "",
                "work",
            ),
        ),
        (
            "Training in Sporthalle B um 18",
            ("18:00-19:00", "Training", "Sporthalle B", "", "work"),
        ),
        ("Surfen im Internet", ("", "Surfen", "Internet", "", "work")),
        (
            "Beim Bäcker Brot holen",
            ("", "Beim Bäcker Brot holen", "", "", "work"),
        ),
        (
            "Internet kündigen",
            ("", "Internet kündigen", "", "", "work"),
        ),
        ("Raum A/B buchen", ("", "Raum A/B buchen", "", "", "work")),
        ("Kaffee in", ("", "Kaffee in", "", "", "work")),
        ("Kaffee im", ("", "Kaffee im", "", "", "work")),
        ("Kaffee bei", ("", "Kaffee bei", "", "", "work")),
        ("Coffee at", ("", "Coffee at", "", "", "work")),
        ("Check in", ("", "Check in", "", "", "work")),
        ("Log in", ("", "Log in", "", "", "work")),
    ]);
    problem_rows(&[
        (
            "Kaffee @",
            INCOMPLETE,
            &["Add a location after “@”"],
            Some(("", "Kaffee", "", "", "work")),
        ),
        (
            "Kaffee in (Kuchen)",
            INCOMPLETE,
            &["Add a location after “in”"],
            Some(("", "Kaffee", "", "Kuchen", "work")),
        ),
    ]);
}

#[test]
fn notes() {
    ready_rows(&[
        ("Essen (Kuchen)", ("", "Essen", "", "Kuchen", "work")),
        (
            "Essen (Mia bringt Kuchen)",
            ("", "Essen", "", "Mia bringt Kuchen", "work"),
        ),
        (
            "Essen (siehe (Plan) unten)",
            ("", "Essen", "", "siehe (Plan) unten", "work"),
        ),
        (
            "Essen (Kuchen), im Cafe Nord",
            ("", "Essen", "Cafe Nord", "Kuchen", "work"),
        ),
        (
            "Essen (Kuchen). Danach Kino",
            ("", "Essen Danach Kino", "", "Kuchen", "work"),
        ),
        (
            "Essen (Kuchen mitbringen",
            ("", "Essen", "", "Kuchen mitbringen", "work"),
        ),
        (
            "Essen Kuchen) mitbringen",
            ("", "Essen Kuchen) mitbringen", "", "", "work"),
        ),
        (
            "Essen / Kuchen im Cafe um 12 in Kalender Antje",
            (
                "",
                "Essen",
                "",
                "Kuchen im Cafe um 12 in Kalender Antje",
                "work",
            ),
        ),
        ("Essen /Kuchen", ("", "Essen", "", "Kuchen", "work")),
        (
            "Essen (Kuchen) / Sahne",
            ("", "Essen / Sahne", "", "Kuchen", "work"),
        ),
        (
            "Essen / Sahne (Kuchen)",
            ("", "Essen", "", "Sahne (Kuchen)", "work"),
        ),
        (
            "Essen (Kuchen) um 12 im Cafe Nord",
            ("12:00-13:00", "Essen", "Cafe Nord", "Kuchen", "work"),
        ),
    ]);
    problem_rows(&[
        (
            "Essen /",
            INCOMPLETE,
            &["Add notes after “/”"],
            Some(("", "Essen", "", "", "work")),
        ),
        (
            "Essen ()",
            INCOMPLETE,
            &["Add notes inside “( )”"],
            Some(("", "Essen", "", "", "work")),
        ),
    ]);
}

#[test]
fn calendars() {
    ready_rows(&[
        (
            "Zahnarzt im Kalender Antje",
            ("", "Zahnarzt", "", "", "antje"),
        ),
        (
            "Zahnarzt in Kalender Antje",
            ("", "Zahnarzt", "", "", "antje"),
        ),
        (
            "Dentist in calendar Antje",
            ("", "Dentist", "", "", "antje"),
        ),
        (
            "Zahnarzt IM KALENDER antje",
            ("", "Zahnarzt", "", "", "antje"),
        ),
        ("Fest im Kalender fam", ("", "Fest", "", "", "familie")),
        ("Plan im Kalender Work", ("", "Plan", "", "", "work")),
        ("Plan im Kalender team", ("", "Plan", "", "", "team")),
        ("Kalender kaufen", ("", "Kalender kaufen", "", "", "work")),
        (
            "Calendar review with Ada",
            ("", "Calendar review with Ada", "", "", "work"),
        ),
        (
            "im Kalender Verein um 19 Sitzung",
            ("19:00-20:00", "Sitzung", "", "", "verein"),
        ),
        (
            "Sitzung im Kalender Verein um 19",
            ("19:00-20:00", "Sitzung", "", "", "verein"),
        ),
        (
            "Sitzung um 19 im Kalender Verein",
            ("19:00-20:00", "Sitzung", "", "", "verein"),
        ),
    ]);
    problem_rows(&[
        (
            "Plan im Kalender Nirgendwo",
            INVALID,
            &["Calendar “Nirgendwo” was not found"],
            Some(("", "Plan", "", "", "")),
        ),
        (
            "Plan im Kalender Holi",
            INVALID,
            &["Calendar “Holi” is read-only"],
            Some(("", "Plan", "", "", "")),
        ),
        (
            "Plan im Kalender wor",
            INVALID,
            &["Calendar “wor” is ambiguous: Work, Team Work"],
            Some(("", "Plan", "", "", "")),
        ),
        (
            "Plan im Kalender",
            INCOMPLETE,
            &["Add a calendar name after “im Kalender”"],
            Some(("", "Plan", "", "", "")),
        ),
    ]);
}

#[test]
fn every_order_of_the_parts() {
    let probe = (
        "18:00-19:00",
        "Probe",
        "Raum 3",
        "Noten mitbringen",
        "verein",
    );
    ready_rows(&[
        (
            "Probe um 18 im Raum 3 (Noten mitbringen) im Kalender Verein",
            probe,
        ),
        (
            "Probe im Raum 3 um 18 im Kalender Verein (Noten mitbringen)",
            probe,
        ),
        (
            "Probe (Noten mitbringen) im Kalender Verein im Raum 3 um 18",
            probe,
        ),
        (
            "Probe im Kalender Verein (Noten mitbringen) um 18 im Raum 3",
            probe,
        ),
        (
            "um 18 Probe im Kalender Verein im Raum 3 (Noten mitbringen)",
            probe,
        ),
        (
            "im Raum 3 (Noten mitbringen) um 18 Probe im Kalender Verein",
            probe,
        ),
        (
            "(Noten mitbringen) Probe im Kalender Verein um 18 im Raum 3",
            probe,
        ),
        (
            "18:00 Probe @ Raum 3 im Kalender Verein / Noten mitbringen",
            probe,
        ),
        (
            "Probe 18 Uhr bei Raum 3 in Kalender Verein / Noten mitbringen",
            probe,
        ),
    ]);
}

#[test]
fn the_examples_of_the_brief() {
    ready_rows(&[
        (
            "von 12 bis 14 mit Heino Mittagessen im Sonstworestaurant (bring Bargeld mit)",
            (
                "12:00-14:00",
                "mit Heino Mittagessen",
                "Sonstworestaurant",
                "bring Bargeld mit",
                "work",
            ),
        ),
        (
            "Zahnarzt um 9 im Kalender Antje",
            ("09:00-10:00", "Zahnarzt", "", "", "antje"),
        ),
        (
            "Lunch with Ada at 12:30 at Cafe Nord",
            ("12:30-13:30", "Lunch with Ada", "Cafe Nord", "", "work"),
        ),
        ("Urlaub", ("", "Urlaub", "", "", "work")),
        (
            "14-16 Stand-up @ Room 3 / Bring the slides",
            (
                "14:00-16:00",
                "Stand-up",
                "Room 3",
                "Bring the slides",
                "work",
            ),
        ),
        (
            "morgen Frühstück in calendar Work",
            ("", "morgen Frühstück", "", "", "work"),
        ),
        (
            "Meeting in Berlin mit Ada",
            ("", "Meeting mit Ada", "Berlin", "", "work"),
        ),
        ("Surfen im Internet", ("", "Surfen", "Internet", "", "work")),
    ]);
}

#[test]
fn titles_and_white_space() {
    ready_rows(&[
        (
            "Jahresplanung für das Vereinsfest mit Kuchenbuffet, Tombola und Musik am Abend",
            (
                "",
                "Jahresplanung für das Vereinsfest mit Kuchenbuffet, Tombola und Musik am Abend",
                "",
                "",
                "work",
            ),
        ),
        (
            "Frühstück 🥐 mit Jürgen und Zoë @ Café Müller",
            (
                "",
                "Frühstück 🥐 mit Jürgen und Zoë",
                "Café Müller",
                "",
                "work",
            ),
        ),
        ("🎉🎂", ("", "🎉🎂", "", "", "work")),
        (
            "Essen  um\t12   im  Cafe Nord",
            ("12:00-13:00", "Essen", "Cafe Nord", "", "work"),
        ),
        ("  Essen um 12  ", ("12:00-13:00", "Essen", "", "", "work")),
        ("\tEssen\t", ("", "Essen", "", "", "work")),
    ]);
    let no_title: &[&str] = &["Add an event title"];
    problem_rows(&[
        ("", INCOMPLETE, no_title, Some(("", "", "", "", "work"))),
        ("   ", INCOMPLETE, no_title, Some(("", "", "", "", "work"))),
        (
            "14:00",
            INCOMPLETE,
            no_title,
            Some(("14:00-15:00", "", "", "", "work")),
        ),
        (
            "um 12",
            INCOMPLETE,
            no_title,
            Some(("12:00-13:00", "", "", "", "work")),
        ),
        (
            "im Cafe Nord",
            INCOMPLETE,
            no_title,
            Some(("", "", "Cafe Nord", "", "work")),
        ),
        (
            "(Kuchen)",
            INCOMPLETE,
            no_title,
            Some(("", "", "", "Kuchen", "work")),
        ),
        (
            "im Kalender Antje",
            INCOMPLETE,
            no_title,
            Some(("", "", "", "", "antje")),
        ),
    ]);
}

#[test]
fn a_repeated_phrase_stays_text_in_the_current_part() {
    ready_rows(&[
        (
            "Kaffee @ Cafe Nord @ Bar",
            ("", "Kaffee", "Cafe Nord @ Bar", "", "work"),
        ),
        (
            "Kaffee im Cafe Nord in Raum 3",
            ("", "Kaffee", "Cafe Nord in Raum 3", "", "work"),
        ),
        (
            "Kaffee bei Mia at Cafe Nord",
            ("", "Kaffee", "Mia at Cafe Nord", "", "work"),
        ),
        (
            "Kaffee (Kuchen) (Sahne)",
            ("", "Kaffee (Sahne)", "", "Kuchen", "work"),
        ),
        (
            "Essen um 12 um 14",
            ("12:00-13:00", "Essen um 14", "", "", "work"),
        ),
        (
            "Essen 12-13 at 14",
            ("12:00-13:00", "Essen at 14", "", "", "work"),
        ),
        (
            "Essen um 12 im Cafe um 14",
            ("12:00-13:00", "Essen", "Cafe um 14", "", "work"),
        ),
    ]);
    problem_rows(&[(
        "Plan im Kalender Antje im Kalender Work",
        INVALID,
        &["Calendar “Antje im Kalender Work” was not found"],
        Some(("", "Plan", "", "", "")),
    )]);
}

/// One expected repeat: the period, the interval, the weekday codes and the count.
type Rule<'a> = (RecurrenceFrequency, u32, &'a [&'a str], Option<u32>);

/// One line with days or a repeat: the input, the draft, the days from the test date
/// (Thursday 2026-11-05) to the first day, the length of an all-day event and the rule.
type Spanned<'a> = (&'a str, Draft<'a>, i64, i64, Option<Rule<'a>>);

const DAILY: RecurrenceFrequency = RecurrenceFrequency::Daily;
const WEEKLY: RecurrenceFrequency = RecurrenceFrequency::Weekly;
const MONTHLY: RecurrenceFrequency = RecurrenceFrequency::Monthly;
const YEARLY: RecurrenceFrequency = RecurrenceFrequency::Yearly;

/// Turns a row with days or a repeat into the `Line` of the shared helpers.
fn spanned_line((_, draft, first_day, days, rule): Spanned<'_>) -> Line<'_> {
    let recurrence =
        rule.map(
            |(frequency, interval, days_of_week, occurrence_count)| RecurrenceRule {
                frequency,
                interval,
                days_of_week: days_of_week.iter().map(|&day| day.into()).collect(),
                occurrence_count,
                end_date: None,
            },
        );
    Line {
        first_day,
        days,
        recurrence: recurrence.into_iter().collect(),
        ..line(draft)
    }
}

/// Checks rows that must be ready, with the whole draft and its rule.
fn spanned_rows(rows: &[Spanned<'_>]) {
    for &row in rows {
        assert_line(row.0, &spanned_line(row));
    }
}

#[test]
fn days_phrases() {
    spanned_rows(&[
        ("Urlaub 3 Tage", ("", "Urlaub", "", "", "work"), 0, 3, None),
        (
            "Urlaub für 3 Tage",
            ("", "Urlaub", "", "", "work"),
            0,
            3,
            None,
        ),
        ("3 Tage Urlaub", ("", "Urlaub", "", "", "work"), 0, 3, None),
        (
            "9 Tage Wandern",
            ("", "Wandern", "", "", "work"),
            0,
            9,
            None,
        ),
        (
            "Messe 2 days at Hall B",
            ("", "Messe", "Hall B", "", "work"),
            0,
            2,
            None,
        ),
        (
            "Urlaub 3 Tage in Kalender Familie",
            ("", "Urlaub", "", "", "familie"),
            0,
            3,
            None,
        ),
        (
            "Fahrt im Bus 2 Tage (Proviant)",
            ("", "Fahrt", "Bus", "Proviant", "work"),
            0,
            2,
            None,
        ),
        ("Kur 366 Tage", ("", "Kur", "", "", "work"), 0, 366, None),
        ("1 Tag Ausflug", ("", "Ausflug", "", "", "work"), 0, 1, None),
    ]);
}

#[test]
fn days_phrases_that_stay_text() {
    spanned_rows(&[
        (
            "0 Tage Ausflug",
            ("", "0 Tage Ausflug", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Ausflug 367 Tage",
            ("", "Ausflug 367 Tage", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Urlaub 3 Tage 2 Tage",
            ("", "Urlaub 2 Tage", "", "", "work"),
            0,
            3,
            None,
        ),
        (
            "Konferenz (2 Tage)",
            ("", "Konferenz", "", "2 Tage", "work"),
            0,
            1,
            None,
        ),
        (
            "Workshop 3 Tage um 9",
            ("09:00-10:00", "Workshop 3 Tage", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Workshop um 9 für 3 Tage",
            ("09:00-10:00", "Workshop für 3 Tage", "", "", "work"),
            0,
            1,
            None,
        ),
    ]);
}

#[test]
fn repeat_phrases_with_a_unit() {
    let thursday: &[&str] = &["TH"];
    spanned_rows(&[
        (
            "Laufen täglich",
            ("", "Laufen", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
        (
            "Laufen jeden Tag",
            ("", "Laufen", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
        (
            "Run every day",
            ("", "Run", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
        (
            "Putzen wöchentlich",
            ("", "Putzen", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, thursday, None)),
        ),
        (
            "Miete monatlich",
            ("", "Miete", "", "", "work"),
            0,
            1,
            Some((MONTHLY, 1, &[], None)),
        ),
        (
            "Miete jeden Monat",
            ("", "Miete", "", "", "work"),
            0,
            1,
            Some((MONTHLY, 1, &[], None)),
        ),
        (
            "Feier jährlich",
            ("", "Feier", "", "", "work"),
            0,
            1,
            Some((YEARLY, 1, &[], None)),
        ),
        (
            "Inventur JÄHRLICH",
            ("", "Inventur", "", "", "work"),
            0,
            1,
            Some((YEARLY, 1, &[], None)),
        ),
        (
            "Gießen alle 3 Tage",
            ("", "Gießen", "", "", "work"),
            0,
            1,
            Some((DAILY, 3, &[], None)),
        ),
        (
            "Treffen alle 2 Wochen",
            ("", "Treffen", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 2, thursday, None)),
        ),
        (
            "Ablesen alle 6 Monate",
            ("", "Ablesen", "", "", "work"),
            0,
            1,
            Some((MONTHLY, 6, &[], None)),
        ),
        (
            "Wartung alle 2 Jahre",
            ("", "Wartung", "", "", "work"),
            0,
            1,
            Some((YEARLY, 2, &[], None)),
        ),
        (
            "Sync every 2 weeks",
            ("", "Sync", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 2, thursday, None)),
        ),
    ]);
}

#[test]
fn repeat_phrases_with_weekdays() {
    spanned_rows(&[
        (
            "Chor jeden Donnerstag",
            ("", "Chor", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, &["TH"], None)),
        ),
        (
            "Chor jeden Mo",
            ("", "Chor", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
        (
            "Jeden MO Team",
            ("", "Team", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
        (
            "Sport jeden Mo, Mi und Fr",
            ("", "Sport", "", "", "work"),
            1,
            1,
            Some((WEEKLY, 1, &["MO", "WE", "FR"], None)),
        ),
        (
            "Kurs jeden Mo und Kuchen",
            ("", "Kurs und Kuchen", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
        (
            "Kurs montags",
            ("", "Kurs", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
        (
            "Kurs montags und mittwochs",
            ("", "Kurs", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO", "WE"], None)),
        ),
        (
            "Gym on Mondays",
            ("", "Gym", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
        (
            "Gym every Mon and Thu",
            ("", "Gym", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, &["MO", "TH"], None)),
        ),
        (
            "Gym every Mon, Wed, and Fri at 7",
            ("07:00-08:00", "Gym", "", "", "work"),
            1,
            1,
            Some((WEEKLY, 1, &["MO", "WE", "FR"], None)),
        ),
    ]);
}

#[test]
fn repeat_counts() {
    spanned_rows(&[
        (
            "Kurs jeden Mo 5 mal",
            ("", "Kurs", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], Some(5))),
        ),
        (
            "Kurs täglich 10x",
            ("", "Kurs", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], Some(10))),
        ),
        (
            "Course every week 3 times",
            ("", "Course", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, &["TH"], Some(3))),
        ),
        ("2x Kaffee", ("", "2x Kaffee", "", "", "work"), 0, 1, None),
        (
            "5 mal Kaffee",
            ("", "5 mal Kaffee", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Kaffee täglich 0 mal",
            ("", "Kaffee 0 mal", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
        (
            "Kurs 5 mal täglich",
            ("", "Kurs 5 mal", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
        (
            "Kurs täglich um 9 5x",
            ("09:00-10:00", "Kurs 5x", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
    ]);
}

#[test]
fn repeat_words_that_stay_text() {
    spanned_rows(&[
        (
            "Party für jeden",
            ("", "Party für jeden", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Every Breath",
            ("", "Every Breath", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Alle meine Entchen",
            ("", "Alle meine Entchen", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Wochenmarkt",
            ("", "Wochenmarkt", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Treffen alle 0 Wochen",
            ("", "Treffen alle 0 Wochen", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Call home every so often",
            ("", "Call home every so often", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Lesen (jeden Tag)",
            ("", "Lesen", "", "jeden Tag", "work"),
            0,
            1,
            None,
        ),
        (
            "Plan täglich jeden Mo",
            ("", "Plan jeden Mo", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
    ]);
}

#[test]
fn days_and_repeats_with_the_other_parts() {
    spanned_rows(&[
        (
            "Yoga um 18 jeden Mo und Do im Kalender Antje",
            ("18:00-19:00", "Yoga", "", "", "antje"),
            0,
            1,
            Some((WEEKLY, 1, &["MO", "TH"], None)),
        ),
        (
            "Stand-up 9:30-9:45 jeden Mo, Di und Mi @ Room 3",
            ("09:30-09:45", "Stand-up", "Room 3", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO", "TU", "WE"], None)),
        ),
        (
            "Messe 3 Tage jedes Jahr",
            ("", "Messe", "", "", "work"),
            0,
            3,
            Some((YEARLY, 1, &[], None)),
        ),
        (
            "Camp jeden Sa 2 Tage im Wald",
            ("", "Camp", "Wald", "", "work"),
            2,
            2,
            Some((WEEKLY, 1, &["SA"], None)),
        ),
        (
            "Lauf täglich 3 Tage um 7",
            ("07:00-08:00", "Lauf 3 Tage", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
        (
            "Urlaub jährlich für 2 Wochen",
            ("", "Urlaub", "", "", "work"),
            0,
            14,
            Some((YEARLY, 1, &[], None)),
        ),
    ]);
}

/// The rows of the grammar decisions of 19 November 2026 after the first review.
#[test]
fn every_other_period_and_the_workdays() {
    let workdays: &[&str] = &["MO", "TU", "WE", "TH", "FR"];
    spanned_rows(&[
        (
            "Gießen jeden zweiten Tag",
            ("", "Gießen", "", "", "work"),
            0,
            1,
            Some((DAILY, 2, &[], None)),
        ),
        (
            "Putzen jede zweite Woche",
            ("", "Putzen", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 2, &["TH"], None)),
        ),
        (
            "Miete jeden zweiten Monat",
            ("", "Miete", "", "", "work"),
            0,
            1,
            Some((MONTHLY, 2, &[], None)),
        ),
        (
            "Run every other day",
            ("", "Run", "", "", "work"),
            0,
            1,
            Some((DAILY, 2, &[], None)),
        ),
        (
            "Sync every other week",
            ("", "Sync", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 2, &["TH"], None)),
        ),
        (
            "Bill every other month",
            ("", "Bill", "", "", "work"),
            0,
            1,
            Some((MONTHLY, 2, &[], None)),
        ),
        (
            "Party für jeden zweiten",
            ("", "Party für jeden zweiten", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Standup werktags",
            ("", "Standup", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, workdays, None)),
        ),
        (
            "Standup weekdays",
            ("", "Standup", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, workdays, None)),
        ),
        (
            "Standup on weekdays",
            ("", "Standup", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, workdays, None)),
        ),
        (
            "Standup Mo-Fr um 9",
            ("09:00-10:00", "Standup", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, workdays, None)),
        ),
        (
            "Standup Mon-Fri",
            ("", "Standup", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, workdays, None)),
        ),
    ]);
}

#[test]
fn a_bare_hour_after_a_leading_repeat() {
    spanned_rows(&[
        (
            "täglich 5x 9 Laufen",
            ("09:00-10:00", "Laufen", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], Some(5))),
        ),
        (
            "täglich 9 Laufen",
            ("09:00-10:00", "Laufen", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
        (
            "jeden Mo 18 Yoga",
            ("18:00-19:00", "Yoga", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
        (
            "Laufen täglich 9",
            ("", "Laufen täglich 9", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "täglich Raum 9",
            ("", "täglich Raum 9", "", "", "work"),
            0,
            1,
            None,
        ),
    ]);
}

#[test]
fn weeks_phrases() {
    spanned_rows(&[
        (
            "Urlaub 2 Wochen",
            ("", "Urlaub", "", "", "work"),
            0,
            14,
            None,
        ),
        (
            "Urlaub für 1 Woche",
            ("", "Urlaub", "", "", "work"),
            0,
            7,
            None,
        ),
        (
            "Trip for 2 weeks",
            ("", "Trip", "", "", "work"),
            0,
            14,
            None,
        ),
        ("Kur 52 Wochen", ("", "Kur", "", "", "work"), 0, 364, None),
        (
            "Kur 53 Wochen",
            ("", "Kur 53 Wochen", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Treffen alle 2 Wochen",
            ("", "Treffen", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 2, &["TH"], None)),
        ),
        (
            "Kurs 2 Wochen um 9",
            ("09:00-10:00", "Kurs 2 Wochen", "", "", "work"),
            0,
            1,
            None,
        ),
    ]);
}

#[test]
fn decisions_that_keep_the_first_candidate() {
    spanned_rows(&[
        (
            "Plan on montags",
            ("", "Plan on", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
        (
            "Plan alle 0 Wochen",
            ("", "Plan alle 0 Wochen", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Plan 367 Tage",
            ("", "Plan 367 Tage", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Plan täglich 0 mal",
            ("", "Plan 0 mal", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
    ]);
}

/// The rows of the pre-review: a repeat word without a lead is a repeat only at the end of its
/// part, and never in the calendar name.
#[test]
fn a_repeat_word_without_a_lead_ends_its_part() {
    let workdays: &[&str] = &["MO", "TU", "WE", "TH", "FR"];
    spanned_rows(&[
        (
            "Daily Standup um 9",
            ("09:00-10:00", "Daily Standup", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Standup um 9 daily",
            ("09:00-10:00", "Standup", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
        (
            "Weekly Review",
            ("", "Weekly Review", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Monthly Report",
            ("", "Monthly Report", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Wöchentlich Putzen",
            ("", "Wöchentlich Putzen", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Montags Meeting",
            ("", "Montags Meeting", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Werktags Frühstück",
            ("", "Werktags Frühstück", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Review weekly",
            ("", "Review", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, &["TH"], None)),
        ),
        (
            "Meeting montags",
            ("", "Meeting", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
        (
            "Putzen wöchentlich @ Flur",
            ("", "Putzen", "Flur", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, &["TH"], None)),
        ),
        (
            "Putzen täglich (Bad)",
            ("", "Putzen", "", "Bad", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
        (
            "Putzen täglich / Bad",
            ("", "Putzen", "", "Bad", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
        (
            "Report monthly im Kalender Verein",
            ("", "Report", "", "", "verein"),
            0,
            1,
            Some((MONTHLY, 1, &[], None)),
        ),
        (
            "Messe jährlich 3 Tage",
            ("", "Messe", "", "", "work"),
            0,
            3,
            Some((YEARLY, 1, &[], None)),
        ),
        (
            "Kurs täglich 5x Yoga",
            ("", "Kurs täglich 5x Yoga", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Standup weekdays um 9",
            ("09:00-10:00", "Standup", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, workdays, None)),
        ),
        (
            "Weekdays Standup um 9",
            ("09:00-10:00", "Weekdays Standup", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Jeden Tag Wochenmarkt",
            ("", "Wochenmarkt", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
        (
            "Gym on Mondays Team",
            ("", "Gym Team", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
        (
            "Plan im Kalender Daily",
            ("", "Plan", "", "", "daily"),
            0,
            1,
            None,
        ),
    ]);
}

/// The rows of the decisions after the pre-review: a repeat with a lead ends a calendar name,
/// and `mit` and `with` end a part after a repeat word without a lead.
#[test]
fn a_lead_ends_the_calendar_name_and_with_ends_a_repeat_word() {
    spanned_rows(&[
        (
            "Plan im Kalender Antje jeden Mo",
            ("", "Plan", "", "", "antje"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
        (
            "Plan im Kalender Antje every other week",
            ("", "Plan", "", "", "antje"),
            0,
            1,
            Some((WEEKLY, 2, &["TH"], None)),
        ),
        (
            "Plan täglich mit Ada",
            ("", "Plan mit Ada", "", "", "work"),
            0,
            1,
            Some((DAILY, 1, &[], None)),
        ),
        (
            "Lunch weekly with Ada",
            ("", "Lunch with Ada", "", "", "work"),
            0,
            1,
            Some((WEEKLY, 1, &["TH"], None)),
        ),
    ]);
    problem_rows(&[(
        "Plan im Kalender Daily täglich",
        INVALID,
        &["Calendar “Daily täglich” was not found"],
        Some(("", "Plan", "", "", "")),
    )]);
}

/// One line with a days phrase and a repeat: the input, the warning or `""` for a ready line,
/// the first day, the length in days and the rule.
type Conflict<'a> = (&'a str, &'a str, i64, i64, Rule<'a>);

/// Checks that an event is at most as long as the period of its repeat. A longer event is
/// invalid, and the draft keeps both values for the editor.
fn conflict_rows(rows: &[Conflict<'_>]) {
    for &(input, warning, first_day, days, rule) in rows {
        let row = (
            input,
            ("", "Plan", "", "", "work"),
            first_day,
            days,
            Some(rule),
        );
        if warning.is_empty() {
            spanned_rows(&[row]);
            continue;
        }
        let result = parse_line(input);
        assert_eq!(result.status, INVALID, "{input:?}");
        assert_eq!(result.warnings, [warning], "{input:?}");
        assert_eq!(result.draft, Some(spanned_line(row).draft()), "{input:?}");
    }
}

#[test]
fn an_event_is_at_most_as_long_as_its_repeat_period() {
    conflict_rows(&[
        ("Plan 1 Tag täglich", "", 0, 1, (DAILY, 1, &[], None)),
        (
            "Plan 2 Tage täglich",
            "An event of 2 days cannot repeat daily",
            0,
            2,
            (DAILY, 1, &[], None),
        ),
        (
            "Plan 3 Tage täglich",
            "An event of 3 days cannot repeat daily",
            0,
            3,
            (DAILY, 1, &[], None),
        ),
        ("Plan 2 Tage alle 2 Tage", "", 0, 2, (DAILY, 2, &[], None)),
        (
            "Plan 3 Tage alle 2 Tage",
            "An event of 3 days cannot repeat every 2 days",
            0,
            3,
            (DAILY, 2, &[], None),
        ),
        (
            "Plan 7 Tage wöchentlich",
            "",
            0,
            7,
            (WEEKLY, 1, &["TH"], None),
        ),
        (
            "Plan 8 Tage wöchentlich",
            "An event of 8 days cannot repeat weekly",
            0,
            8,
            (WEEKLY, 1, &["TH"], None),
        ),
        (
            "Plan 10 Tage wöchentlich",
            "An event of 10 days cannot repeat weekly",
            0,
            10,
            (WEEKLY, 1, &["TH"], None),
        ),
        (
            "Plan 2 Wochen wöchentlich",
            "An event of 14 days cannot repeat weekly",
            0,
            14,
            (WEEKLY, 1, &["TH"], None),
        ),
        ("Plan 7 Tage jeden Sa", "", 2, 7, (WEEKLY, 1, &["SA"], None)),
        (
            "Plan 8 Tage jeden Sa",
            "An event of 8 days cannot repeat weekly",
            2,
            8,
            (WEEKLY, 1, &["SA"], None),
        ),
        (
            "Plan 14 Tage alle 2 Wochen",
            "",
            0,
            14,
            (WEEKLY, 2, &["TH"], None),
        ),
        (
            "Plan 15 Tage alle 2 Wochen",
            "An event of 15 days cannot repeat every 2 weeks",
            0,
            15,
            (WEEKLY, 2, &["TH"], None),
        ),
        ("Plan 28 Tage monatlich", "", 0, 28, (MONTHLY, 1, &[], None)),
        (
            "Plan 29 Tage monatlich",
            "An event of 29 days cannot repeat monthly",
            0,
            29,
            (MONTHLY, 1, &[], None),
        ),
        (
            "Plan 56 Tage every 2 months",
            "",
            0,
            56,
            (MONTHLY, 2, &[], None),
        ),
        (
            "Plan 57 Tage every 2 months",
            "An event of 57 days cannot repeat every 2 months",
            0,
            57,
            (MONTHLY, 2, &[], None),
        ),
        ("Plan 365 Tage jährlich", "", 0, 365, (YEARLY, 1, &[], None)),
        (
            "Plan 366 Tage jährlich",
            "An event of 366 days cannot repeat yearly",
            0,
            366,
            (YEARLY, 1, &[], None),
        ),
        (
            "Plan 366 Tage alle 2 Jahre",
            "",
            0,
            366,
            (YEARLY, 2, &[], None),
        ),
    ]);
    // A time makes the days phrase text, so the event is one day long.
    assert_eq!(ready("Plan 3 Tage täglich um 9").title, "Plan 3 Tage");
}

/// The rows of the last grammar decisions: the gap of a weekday list limits the length of the
/// event, `alle` needs a number, and the German short weekday names need a capital letter.
#[test]
fn the_gap_of_a_weekday_list_limits_the_length() {
    conflict_rows(&[
        (
            "Plan 3 Tage jeden Mo und Do",
            "",
            0,
            3,
            (WEEKLY, 1, &["MO", "TH"], None),
        ),
        (
            "Plan 4 Tage jeden Mo und Do",
            "An event of 4 days cannot repeat weekly on MO, TH",
            0,
            4,
            (WEEKLY, 1, &["MO", "TH"], None),
        ),
        (
            "Plan 2 Tage jeden Mo und Sa",
            "",
            2,
            2,
            (WEEKLY, 1, &["MO", "SA"], None),
        ),
        (
            "Plan 3 Tage jeden Mo und Sa",
            "An event of 3 days cannot repeat weekly on MO, SA",
            2,
            3,
            (WEEKLY, 1, &["MO", "SA"], None),
        ),
        (
            "Plan 1 Tag werktags",
            "",
            0,
            1,
            (WEEKLY, 1, &["MO", "TU", "WE", "TH", "FR"], None),
        ),
        (
            "Plan 2 Tage werktags",
            "An event of 2 days cannot repeat weekly on MO, TU, WE, TH, FR",
            0,
            2,
            (WEEKLY, 1, &["MO", "TU", "WE", "TH", "FR"], None),
        ),
    ]);
}

#[test]
fn alle_needs_a_number_and_short_weekdays_need_a_capital() {
    spanned_rows(&[
        (
            "Alle Jahre wieder",
            ("", "Alle Jahre wieder", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Warum sind alle so müde",
            ("", "Warum sind alle so müde", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Plan alle Mo",
            ("", "Plan alle Mo", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Plan im Kalender Antje alle 2 Wochen",
            ("", "Plan", "", "", "antje"),
            0,
            1,
            Some((WEEKLY, 2, &["TH"], None)),
        ),
        (
            "Plan jeden so",
            ("", "Plan jeden so", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Plan jeden do",
            ("", "Plan jeden do", "", "", "work"),
            0,
            1,
            None,
        ),
        (
            "Plan jeden So",
            ("", "Plan", "", "", "work"),
            3,
            1,
            Some((WEEKLY, 1, &["SU"], None)),
        ),
        (
            "Plan jeden Mo und do",
            ("", "Plan und do", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
        (
            "Plan jeden montag",
            ("", "Plan", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
        (
            "Plan every mon",
            ("", "Plan", "", "", "work"),
            4,
            1,
            Some((WEEKLY, 1, &["MO"], None)),
        ),
    ]);
}
