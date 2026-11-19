//! The German and English phrases of the insert line: one test per example and per rule.

use super::{Line, assert_line, invalid, local, local_range, ready};
use chrono::NaiveDateTime;

#[test]
fn a_german_line_fills_the_time_the_location_and_the_notes() {
    assert_line(
        "von 12 bis 14 mit Heino Mittagessen im Sonstworestaurant (bring Bargeld mit)",
        &Line {
            time: Some(("12:00", "14:00")),
            title: "mit Heino Mittagessen",
            location: Some("Sonstworestaurant"),
            notes: Some("bring Bargeld mit"),
            ..Line::default()
        },
    );
}

#[test]
fn um_takes_the_default_duration_and_im_kalender_selects_the_calendar() {
    assert_line(
        "Zahnarzt um 9 im Kalender Antje",
        &Line {
            time: Some(("09:00", "10:00")),
            title: "Zahnarzt",
            calendar: "antje",
            ..Line::default()
        },
    );
}

#[test]
fn at_before_a_clock_shape_is_a_time_and_before_a_word_a_location() {
    assert_line(
        "Lunch with Ada at 12:30 at Cafe Nord",
        &Line {
            time: Some(("12:30", "13:30")),
            title: "Lunch with Ada",
            location: Some("Cafe Nord"),
            ..Line::default()
        },
    );
}

#[test]
fn a_line_without_a_phrase_is_an_all_day_title() {
    assert_line(
        "Urlaub",
        &Line {
            title: "Urlaub",
            ..Line::default()
        },
    );
}

#[test]
fn the_symbols_still_start_the_location_and_the_notes() {
    assert_line(
        "14-16 Stand-up @ Room 3 / Bring the slides",
        &Line {
            time: Some(("14:00", "16:00")),
            title: "Stand-up",
            location: Some("Room 3"),
            notes: Some("Bring the slides"),
            ..Line::default()
        },
    );
}

#[test]
fn a_date_word_stays_in_the_title() {
    assert_line(
        "morgen Frühstück in calendar Work",
        &Line {
            title: "morgen Frühstück",
            ..Line::default()
        },
    );
}

#[test]
fn mit_ends_the_location_and_goes_to_the_title() {
    assert_line(
        "Meeting in Berlin mit Ada",
        &Line {
            title: "Meeting mit Ada",
            location: Some("Berlin"),
            ..Line::default()
        },
    );
}

#[test]
fn im_starts_a_location_at_the_end_of_the_line() {
    assert_line(
        "Surfen im Internet",
        &Line {
            title: "Surfen",
            location: Some("Internet"),
            ..Line::default()
        },
    );
}

#[test]
fn every_time_phrase_parses() {
    for (input, start, end) in [
        ("Run von 12 bis 14", "12:00", "14:00"),
        ("Run 12:00 bis 14:00", "12:00", "14:00"),
        ("Run 12 Uhr bis 14 Uhr", "12:00", "14:00"),
        ("Run 9:30", "09:30", "10:30"),
        ("Run um 12", "12:00", "13:00"),
        ("Run 12 Uhr", "12:00", "13:00"),
        ("Run 12:30 Uhr", "12:30", "13:30"),
        ("Run um 9 Uhr bis 10:30 Uhr", "09:00", "10:30"),
        ("Run von 09:15 - 11", "09:15", "11:00"),
        ("Run from 12 to 14", "12:00", "14:00"),
        ("Run 12:00 to 14:00", "12:00", "14:00"),
        ("Run von 12-14", "12:00", "14:00"),
        ("Run at 12", "12:00", "13:00"),
        ("Run at 12:30", "12:30", "13:30"),
        ("Run 12-14", "12:00", "14:00"),
        ("Run 9–10:30", "09:00", "10:30"),
        ("Run 12-14 Uhr", "12:00", "14:00"),
        ("9 Uhr Run", "09:00", "10:00"),
    ] {
        assert_line(
            input,
            &Line {
                time: Some((start, end)),
                title: "Run",
                ..Line::default()
            },
        );
    }
}

#[test]
fn a_time_phrase_can_end_at_midnight() {
    let midnight = NaiveDateTime::parse_from_str("2026-11-06 00:00", "%Y-%m-%d %H:%M").unwrap();
    for input in ["Party von 22 bis 24", "Party from 22:00 to 24:00"] {
        let draft = ready(input);
        assert_eq!(draft.title, "Party", "{input}");
        assert_eq!(local_range(&draft), (local("22:00"), midnight), "{input}");
    }
}

#[test]
fn a_time_phrase_with_a_bad_time_is_invalid() {
    assert_eq!(
        invalid("Run von 14 bis 13"),
        ["The end “13” is not after the start “14”"]
    );
    assert_eq!(invalid("Run um 25"), ["“25” is not a valid time"]);
    assert_eq!(invalid("Run at 9:60"), ["“9:60” is not a valid time"]);
}

#[test]
fn a_link_word_without_a_second_shape_stays_text() {
    assert_line(
        "Run um 12 bis Mittag",
        &Line {
            time: Some(("12:00", "13:00")),
            title: "Run bis Mittag",
            ..Line::default()
        },
    );
    assert_line(
        "Talk to Ada",
        &Line {
            title: "Talk to Ada",
            ..Line::default()
        },
    );
}

#[test]
fn every_calendar_phrase_wins_over_the_location_phrase() {
    for input in [
        "Zahnarzt im Kalender Antje",
        "Zahnarzt in Kalender Antje",
        "Zahnarzt in calendar Antje",
    ] {
        assert_line(
            input,
            &Line {
                title: "Zahnarzt",
                calendar: "antje",
                ..Line::default()
            },
        );
    }
}

#[test]
fn every_location_phrase_starts_a_location() {
    for input in [
        "Lunch im Cafe",
        "Lunch in Cafe",
        "Lunch bei Cafe",
        "Lunch at Cafe",
        "Lunch @ Cafe",
    ] {
        assert_line(
            input,
            &Line {
                title: "Lunch",
                location: Some("Cafe"),
                ..Line::default()
            },
        );
    }
}

#[test]
fn the_location_runs_to_the_next_phrase_marker_or_parenthesis() {
    assert_line(
        "Lunch im Cafe Nord um 12 Team / Karte",
        &Line {
            time: Some(("12:00", "13:00")),
            title: "Lunch Team",
            location: Some("Cafe Nord"),
            notes: Some("Karte"),
            ..Line::default()
        },
    );
    assert_line(
        "Kuchen bei Oma Erna (Sahne) in Kalender Privat",
        &Line {
            title: "Kuchen",
            location: Some("Oma Erna"),
            notes: Some("Sahne"),
            calendar: "private",
            ..Line::default()
        },
    );
}

#[test]
fn with_and_mit_end_every_location() {
    assert_line(
        "Dinner at Nord with Ada and Bo",
        &Line {
            title: "Dinner with Ada and Bo",
            location: Some("Nord"),
            ..Line::default()
        },
    );
    assert_line(
        "Kaffee @ Cafe MIT Garten",
        &Line {
            title: "Kaffee MIT Garten",
            location: Some("Cafe"),
            ..Line::default()
        },
    );
}

#[test]
fn parentheses_hold_every_word_as_notes() {
    assert_line(
        "Lunch (bring im Kalender um 12 @ x / y) Team",
        &Line {
            title: "Lunch Team",
            notes: Some("bring im Kalender um 12 @ x / y"),
            ..Line::default()
        },
    );
    assert_line(
        "Lunch ( Karte ) Team",
        &Line {
            title: "Lunch Team",
            notes: Some("Karte"),
            ..Line::default()
        },
    );
}

#[test]
fn parentheses_inside_the_notes_stay_text() {
    for (input, notes) in [
        ("Lunch (siehe (Anhang) unten)", "siehe (Anhang) unten"),
        ("Lunch (Seite (3))", "Seite (3)"),
        ("Lunch / bring (Geld) mit", "bring (Geld) mit"),
    ] {
        assert_line(
            input,
            &Line {
                title: "Lunch",
                notes: Some(notes),
                ..Line::default()
            },
        );
    }
}

#[test]
fn punctuation_after_the_closing_parenthesis_is_dropped() {
    assert_line(
        "Lunch (bring cash), im Cafe",
        &Line {
            title: "Lunch",
            location: Some("Cafe"),
            notes: Some("bring cash"),
            ..Line::default()
        },
    );
    for (input, title, notes) in [
        ("Lunch (x),", "Lunch", "x"),
        ("Lunch (x)!? Team", "Lunch Team", "x"),
        ("Lunch (Notiz). Team", "Lunch Team", "Notiz"),
        ("Lunch (a)b", "Lunch b", "a"),
        (
            "Lunch (siehe (Anhang)). Team",
            "Lunch Team",
            "siehe (Anhang)",
        ),
    ] {
        assert_line(
            input,
            &Line {
                title,
                notes: Some(notes),
                ..Line::default()
            },
        );
    }
}

#[test]
fn an_open_parenthesis_runs_to_the_end_of_the_line() {
    assert_line(
        "Lunch (bring Geld",
        &Line {
            title: "Lunch",
            notes: Some("bring Geld"),
            ..Line::default()
        },
    );
}

#[test]
fn slash_notes_run_to_the_end_of_the_line() {
    assert_line(
        "Lunch / bring the cash in the bag at 12 (small)",
        &Line {
            title: "Lunch",
            notes: Some("bring the cash in the bag at 12 (small)"),
            ..Line::default()
        },
    );
}

#[test]
fn a_bare_calendar_word_is_title_text() {
    for input in ["Kalender kaufen", "Calendar review with Ada"] {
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
fn von_and_from_need_an_end() {
    assert_line(
        "Geschenk von 3 Kollegen",
        &Line {
            title: "Geschenk von 3 Kollegen",
            ..Line::default()
        },
    );
}

#[test]
fn a_word_link_without_a_lead_needs_marked_ends() {
    assert_line(
        "Bring 2 to 3 bottles",
        &Line {
            title: "Bring 2 to 3 bottles",
            ..Line::default()
        },
    );
    assert_line(
        "12:00 to 14:00 Workshop",
        &Line {
            time: Some(("12:00", "14:00")),
            title: "Workshop",
            ..Line::default()
        },
    );
}

#[test]
fn a_later_phrase_of_a_started_part_stays_text() {
    assert_line(
        "Lunch um 12 at 14 Uhr",
        &Line {
            time: Some(("12:00", "13:00")),
            title: "Lunch at 14 Uhr",
            ..Line::default()
        },
    );
    assert_line(
        "Meeting im Cafe in Mitte",
        &Line {
            title: "Meeting",
            location: Some("Cafe in Mitte"),
            ..Line::default()
        },
    );
    assert_line(
        "Lunch (Karte) (Geld)",
        &Line {
            title: "Lunch (Geld)",
            notes: Some("Karte"),
            ..Line::default()
        },
    );
}

#[test]
fn the_keywords_match_without_case() {
    assert_line(
        "Lunch UM 12 Uhr IM Cafe IN KALENDER privat",
        &Line {
            time: Some(("12:00", "13:00")),
            title: "Lunch",
            location: Some("Cafe"),
            calendar: "private",
            ..Line::default()
        },
    );
}

#[test]
fn a_keyword_inside_a_word_is_text() {
    let input = "Surfen Internet Imbiss Bilanz Kalendermonat Uhrwerk Atlas Umzug 12Uhr";
    assert_line(
        input,
        &Line {
            title: input,
            ..Line::default()
        },
    );
}
