//! The German and English phrases of the insert line: one test per example and per rule.

use super::{DATE, Line, assert_line, invalid, local, local_on, local_range, ready};
use crate::model::{EventTimeInput, RecurrenceFrequency};
use jiff::civil::{DateTime, date};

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
    let midnight = DateTime::strptime("%Y-%m-%d %H:%M", "2026-11-06 00:00").unwrap();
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

/// Gives the period, the interval and the weekday codes of the one rule of a ready line.
fn rule_of(input: &str) -> (RecurrenceFrequency, u32, Vec<String>, Option<u32>) {
    let draft = ready(input);
    assert_eq!(draft.title, "Plan", "{input}");
    let [rule] = draft.recurrence.as_slice() else {
        panic!("one rule: {input}: {draft:?}");
    };
    (
        rule.frequency,
        rule.interval,
        rule.days_of_week.clone(),
        rule.occurrence_count,
    )
}

#[test]
fn every_repeat_word_gives_its_period() {
    let rows = [
        ("Plan täglich", RecurrenceFrequency::Daily),
        ("Plan daily", RecurrenceFrequency::Daily),
        ("Plan jeden Tag", RecurrenceFrequency::Daily),
        ("Plan every day", RecurrenceFrequency::Daily),
        ("Plan wöchentlich", RecurrenceFrequency::Weekly),
        ("Plan weekly", RecurrenceFrequency::Weekly),
        ("Plan jede Woche", RecurrenceFrequency::Weekly),
        ("Plan every week", RecurrenceFrequency::Weekly),
        ("Plan monatlich", RecurrenceFrequency::Monthly),
        ("Plan monthly", RecurrenceFrequency::Monthly),
        ("Plan jeden Monat", RecurrenceFrequency::Monthly),
        ("Plan every month", RecurrenceFrequency::Monthly),
        ("Plan jährlich", RecurrenceFrequency::Yearly),
        ("Plan yearly", RecurrenceFrequency::Yearly),
        ("Plan jedes Jahr", RecurrenceFrequency::Yearly),
        ("Plan every year", RecurrenceFrequency::Yearly),
    ];
    for (input, frequency) in rows {
        assert_eq!(rule_of(input).0, frequency, "{input}");
        assert_eq!(rule_of(input).1, 1, "{input}");
    }
}

#[test]
fn every_unit_after_a_number_gives_the_interval() {
    let rows = [
        ("Plan alle 2 Tage", RecurrenceFrequency::Daily),
        ("Plan alle 2 Wochen", RecurrenceFrequency::Weekly),
        ("Plan alle 2 Monate", RecurrenceFrequency::Monthly),
        ("Plan alle 2 Jahre", RecurrenceFrequency::Yearly),
        ("Plan every 2 days", RecurrenceFrequency::Daily),
        ("Plan every 2 weeks", RecurrenceFrequency::Weekly),
        ("Plan every 2 months", RecurrenceFrequency::Monthly),
        ("Plan every 2 years", RecurrenceFrequency::Yearly),
    ];
    for (input, frequency) in rows {
        assert_eq!(rule_of(input).0, frequency, "{input}");
        assert_eq!(rule_of(input).1, 2, "{input}");
    }
}

#[test]
fn a_weekly_interval_takes_its_weekdays() {
    let rows = [
        ("Plan every 2 weeks on Monday", vec!["MO"]),
        ("Plan every 2 weeks on Mondays", vec!["MO"]),
        ("Plan every 3 weeks on Tue and Thu", vec!["TU", "TH"]),
        ("Plan alle 2 Wochen montags", vec!["MO"]),
        ("Plan alle 2 Wochen am Mo und Do", vec!["MO", "TH"]),
    ];
    for (input, days) in rows {
        let (frequency, interval, codes, _) = rule_of(input);
        assert_eq!(frequency, RecurrenceFrequency::Weekly, "{input}");
        assert!(interval > 1, "{input}");
        assert_eq!(codes, days, "{input}");
    }
}

#[test]
fn every_weekday_word_gives_its_day() {
    let codes = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    let german = [
        "Montag",
        "Dienstag",
        "Mittwoch",
        "Donnerstag",
        "Freitag",
        "Samstag",
        "Sonntag",
    ];
    let german_short = ["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"];
    let english = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    let english_short = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    for (index, code) in codes.into_iter().enumerate() {
        let inputs = [
            format!("Plan jeden {}", german[index]),
            format!("Plan jeden {}", german_short[index]),
            format!("Plan {}s", german[index].to_lowercase()),
            format!("Plan every {}", english[index]),
            format!("Plan every {}", english_short[index]),
            format!("Plan on {}s", english[index]),
        ];
        for input in inputs {
            let (frequency, _, days, _) = rule_of(&input);
            assert_eq!(frequency, RecurrenceFrequency::Weekly, "{input}");
            assert_eq!(days, [code], "{input}");
        }
    }
}

#[test]
fn a_weekday_list_is_sorted_without_a_repeated_day() {
    for input in [
        "Plan jeden Fr, Mo und Fr",
        "Plan jeden Mo, Fr",
        "Plan freitags und montags",
        "Plan every Fri and Mon",
        "Plan on Fridays, Mondays",
    ] {
        assert_eq!(rule_of(input).2, ["MO", "FR"], "{input}");
    }
}

#[test]
fn the_languages_do_not_mix_in_one_repeat() {
    for input in ["Plan every Mo", "Plan jeden Monday", "Plan every Montag"] {
        let draft = ready(input);
        assert!(draft.recurrence.is_empty(), "{input}");
    }
    assert_eq!(ready("Plan Mondays").title, "Plan Mondays");
}

#[test]
fn every_count_shape_ends_a_repeat() {
    for input in [
        "Plan täglich 3 mal",
        "Plan täglich 3 MAL",
        "Plan täglich 3 times",
        "Plan täglich 3x",
        "Plan täglich 3X",
        "Plan täglich 3×",
    ] {
        assert_eq!(rule_of(input).3, Some(3), "{input}");
    }
}

#[test]
fn every_days_lead_starts_the_days_phrase() {
    for input in [
        "Plan 3 Tage",
        "Plan für 3 Tage",
        "Plan FÜR 3 tage",
        "Plan 3 days",
        "Plan for 3 days",
    ] {
        assert_eq!(
            ready(input).time,
            EventTimeInput::AllDay {
                start_date: DATE,
                end_date_exclusive: date(2026, 11, 8),
            },
            "{input}"
        );
    }
}

#[test]
fn a_moved_start_keeps_the_time_on_the_first_listed_day() {
    // 2026-11-05 is a Thursday. The next Monday is 2026-11-09.
    let draft = ready("Plan jeden Mo um 9");
    assert_eq!(
        local_range(&draft),
        (
            local_on(date(2026, 11, 9), "09:00"),
            local_on(date(2026, 11, 9), "10:00")
        )
    );
}

#[test]
fn am_and_pm_make_a_twelve_hour_time() {
    for (input, start, end) in [
        ("Lunch at 1pm", "13:00", "14:00"),
        ("Lunch at 1 pm", "13:00", "14:00"),
        ("Lunch at 1:30PM", "13:30", "14:30"),
        ("Lunch at 12am", "00:00", "01:00"),
        ("Lunch at 12 pm", "12:00", "13:00"),
        ("Lunch at 11:30 am", "11:30", "12:30"),
        ("Lunch from 1pm to 3pm", "13:00", "15:00"),
        ("Lunch 9am-10am", "09:00", "10:00"),
        ("Lunch from 1 pm to 2 pm", "13:00", "14:00"),
        ("Lunch 9am-1pm", "09:00", "13:00"),
        ("Lunch from 11am to 1pm", "11:00", "13:00"),
    ] {
        assert_line(
            input,
            &Line {
                time: Some((start, end)),
                title: "Lunch",
                ..Line::default()
            },
        );
    }
}

#[test]
fn a_bad_am_or_pm_time_is_invalid() {
    assert_eq!(invalid("Lunch at 13pm"), ["“13pm” is not a valid time"]);
    assert_eq!(invalid("Lunch at 0am"), ["“0am” is not a valid time"]);
    assert_eq!(
        invalid("Lunch 1-2pm"),
        ["Write am or pm after both “1” and “2pm”"]
    );
}

#[test]
fn a_spoken_am_after_a_bare_hour_in_the_middle_stays_german_text() {
    assert_line(
        "Treffen 3 am Bahnhof",
        &Line {
            title: "Treffen 3 am Bahnhof",
            ..Line::default()
        },
    );
}

#[test]
fn a_german_am_after_a_time_stays_text() {
    for (input, time, title) in [
        (
            "Treffen 14:00 am Bahnhof",
            ("14:00", "15:00"),
            "Treffen am Bahnhof",
        ),
        (
            "Treffen um 14 am Bahnhof",
            ("14:00", "15:00"),
            "Treffen am Bahnhof",
        ),
        ("14 am Bahnhof", ("14:00", "15:00"), "am Bahnhof"),
        (
            "Treffen von 9 bis 10 am Bahnhof",
            ("09:00", "10:00"),
            "Treffen am Bahnhof",
        ),
        (
            "Treffen um 10 am Bahnhof",
            ("10:00", "11:00"),
            "Treffen am Bahnhof",
        ),
    ] {
        assert_line(
            input,
            &Line {
                time: Some(time),
                title,
                ..Line::default()
            },
        );
    }
}

#[test]
fn a_spoken_pm_counts_in_the_middle_of_the_line() {
    for (input, time, location, notes) in [
        (
            "Dinner at 7 pm (bring wine)",
            ("19:00", "20:00"),
            None,
            Some("bring wine"),
        ),
        (
            "Dinner at 1 pm @Cafe",
            ("13:00", "14:00"),
            Some("Cafe"),
            None,
        ),
        ("7 pm Dinner", ("19:00", "20:00"), None, None),
        (
            "Dinner from 1 pm to 2 pm (bring wine)",
            ("13:00", "14:00"),
            None,
            Some("bring wine"),
        ),
    ] {
        assert_line(
            input,
            &Line {
                time: Some(time),
                title: "Dinner",
                location,
                notes,
                ..Line::default()
            },
        );
    }
}

#[test]
fn a_spoken_pm_only_after_the_end_is_invalid() {
    assert_eq!(
        invalid("Lunch from 1 to 2 pm"),
        ["Write am or pm after both “1” and “2 pm”"]
    );
    assert_eq!(
        invalid("Lunch from 1 to 2 pm @Cafe"),
        ["Write am or pm after both “1” and “2 pm”"]
    );
}

#[test]
fn a_german_am_stays_text_next_to_a_spoken_pm() {
    assert_line(
        "Treffen um 3 pm am Bahnhof",
        &Line {
            time: Some(("15:00", "16:00")),
            title: "Treffen am Bahnhof",
            ..Line::default()
        },
    );
    assert_line(
        "Bern am 18.5.",
        &Line {
            title: "Bern am 18.5.",
            ..Line::default()
        },
    );
}

#[test]
fn a_range_can_end_at_12am_or_0() {
    for (input, start) in [
        ("Party 10pm-12am", "22:00"),
        ("Party 11pm to 12am", "23:00"),
        ("Party from 10 pm to 12 am", "22:00"),
        ("Party von 22 bis 0", "22:00"),
        ("Party 22-0", "22:00"),
    ] {
        assert_line(
            input,
            &Line {
                time: Some((start, "24:00")),
                title: "Party",
                ..Line::default()
            },
        );
    }
}
