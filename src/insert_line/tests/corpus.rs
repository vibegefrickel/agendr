//! A table-driven corpus for the whole insert line parser. All names, places and calendars are
//! invented. Each row gives the full draft or the full problem.

use super::{InsertLineStatus, Line, assert_line, parse_line};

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
