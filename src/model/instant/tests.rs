use super::*;
use crate::model::{Alarm, CalendarDateRange, Event, InstantRange, RecurrenceRule};
use jiff::{SignedDuration, civil::date};

/// The texts of the old writer, the date crate before `jiff`: `to_rfc3339()`, the serde form and
/// the compact quarantine name, for one instant and a nanosecond offset. The whole-second and the
/// microsecond rows come from a cache that `agendr --mock` wrote with the old writer.
const OLD_WRITER_FORMS: [(i64, &str, &str, &str); 7] = [
    (
        0,
        "2026-11-19T12:00:00+00:00",
        "2026-11-19T12:00:00Z",
        "20261119T120000.000000000Z",
    ),
    (
        500_000_000,
        "2026-11-19T12:00:00.500+00:00",
        "2026-11-19T12:00:00.500Z",
        "20261119T120000.500000000Z",
    ),
    (
        120_000_000,
        "2026-11-19T12:00:00.120+00:00",
        "2026-11-19T12:00:00.120Z",
        "20261119T120000.120000000Z",
    ),
    (
        185_400_000,
        "2026-11-19T12:00:00.185400+00:00",
        "2026-11-19T12:00:00.185400Z",
        "20261119T120000.185400000Z",
    ),
    (
        123_456_789,
        "2026-11-19T12:00:00.123456789+00:00",
        "2026-11-19T12:00:00.123456789Z",
        "20261119T120000.123456789Z",
    ),
    (
        1,
        "2026-11-19T12:00:00.000000001+00:00",
        "2026-11-19T12:00:00.000000001Z",
        "20261119T120000.000000001Z",
    ),
    (
        1_000,
        "2026-11-19T12:00:00.000001+00:00",
        "2026-11-19T12:00:00.000001Z",
        "20261119T120000.000001000Z",
    ),
];

/// Gives the base instant of the fixtures, 2026-11-19 12:00 UTC.
fn noon() -> Timestamp {
    date(2026, 11, 19)
        .at(12, 0, 0, 0)
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .unwrap()
        .timestamp()
}

#[test]
fn every_text_form_matches_the_old_writer() {
    for (nanoseconds, cache, wire_text, compact_text) in OLD_WRITER_FORMS {
        let instant = noon() + SignedDuration::from_nanos(nanoseconds);
        assert_eq!(rfc3339(instant), cache);
        assert_eq!(wire(instant), wire_text);
        assert_eq!(compact(instant), compact_text);
        assert_eq!(parse(cache).unwrap(), instant);
        assert_eq!(parse(wire_text).unwrap(), instant);
    }
}

#[test]
fn a_cached_row_of_the_old_writer_parses_and_writes_back_byte_identical() {
    // A row of `fetched_ranges` and an event payload that `agendr --mock` wrote with the old
    // writer.
    let fetched = [
        "2026-11-18T23:00:00+00:00",
        "2026-11-20T23:00:00+00:00",
        "2026-11-19T12:47:11.185400+00:00",
    ];
    for text in fetched {
        assert_eq!(rfc3339(parse(text).unwrap()), text);
    }
    let payload = r#"{"id":"mock-review","providerId":"mock-review","seriesId":null,"calendarId":"work","title":"Architecture review","start":"2026-11-19T12:00:00Z","end":"2026-11-19T13:00:00Z","allDay":false,"allDayStartDate":null,"allDayEndDateExclusive":null,"location":"","notes":"","url":"","timeZone":"Europe/Berlin","timeZoneProvenance":"explicitEvent","availability":"busy","organizer":null,"attendees":[],"alarms":[],"recurrence":[],"hasRecurrence":false,"isDetached":false,"invitationStatus":"unknown"}"#;
    let event: Event = serde_json::from_str(payload).unwrap();
    assert_eq!(serde_json::to_string(&event).unwrap(), payload);
    assert_eq!(rfc3339(event.start), "2026-11-19T12:00:00+00:00");
}

#[test]
fn the_serde_forms_of_the_model_match_the_old_writer() {
    let range = InstantRange {
        start: noon(),
        end: noon() + SignedDuration::from_millis(500),
    };
    assert_eq!(
        serde_json::to_string(&range).unwrap(),
        r#"{"start":"2026-11-19T12:00:00Z","end":"2026-11-19T12:00:00.500Z"}"#
    );
    let dates = CalendarDateRange {
        start_date: date(2026, 3, 9),
        end_date_exclusive: date(2026, 3, 10),
    };
    assert_eq!(
        serde_json::to_string(&dates).unwrap(),
        r#"{"startDate":"2026-03-09","endDateExclusive":"2026-03-10"}"#
    );
    let alarm: Alarm = serde_json::from_str(
        r#"{"relativeSeconds":null,"absoluteDate":"2026-11-19T13:00:00+01:00","isEditable":true}"#,
    )
    .unwrap();
    assert_eq!(alarm.absolute_date, Some(noon()));
    assert!(
        serde_json::to_string(&alarm)
            .unwrap()
            .contains(r#""absoluteDate":"2026-11-19T12:00:00Z""#)
    );
    let rule: RecurrenceRule = serde_json::from_str(
        r#"{"frequency":"weekly","interval":1,"daysOfWeek":["TH"],"occurrenceCount":null,"endDate":null}"#,
    )
    .unwrap();
    assert!(
        serde_json::to_string(&rule)
            .unwrap()
            .ends_with(r#""endDate":null}"#)
    );
}

#[test]
fn the_alarm_text_takes_the_rfc_3339_forms_of_the_old_parser() {
    let nine = |hour: i8, minute: i8| {
        date(2026, 9, 1)
            .at(hour, minute, 0, 0)
            .to_zoned_datetime(jiff::tz::TimeZone::UTC)
            .unwrap()
            .timestamp()
    };
    // The old parser took these texts.
    let taken = [
        ("2026-09-01T09:00:00Z", nine(9, 0)),
        ("2026-09-01t09:00:00z", nine(9, 0)),
        ("2026-09-01 09:00:00Z", nine(9, 0)),
        ("2026-09-01T09:00:00+02:00", nine(7, 0)),
        ("2026-09-01T09:00:00-00:00", nine(9, 0)),
        (
            "2026-09-01T09:00:00+23:59",
            nine(9, 1) - SignedDuration::from_hours(24),
        ),
        (
            "2026-09-01T09:00:00.5Z",
            nine(9, 0) + SignedDuration::from_millis(500),
        ),
        (
            "2026-09-01T09:00:00.123456789123Z",
            nine(9, 0) + SignedDuration::from_nanos(123_456_789),
        ),
    ];
    for (text, expected) in taken {
        assert_eq!(parse_rfc3339(text), Some(expected), "{text}");
    }
    // The old parser refused these texts. `jiff` alone takes most of them.
    let refused = [
        "2026-09-01T09:00:00+0200",
        "2026-09-01T09:00:00+02",
        "2026-09-01T09:00Z",
        "2026-09-01T09Z",
        "2026-09-01T09:00:00,5Z",
        "2026-09-01T09:00:00Z[Europe/Berlin]",
        "20260901T090000Z",
        "+002026-09-01T09:00:00Z",
        " 2026-09-01T09:00:00Z",
        "2026-09-01T09:00:00Z ",
        "2026-9-1T09:00:00Z",
        "2026-09-01T24:00:00Z",
        "2026-09-01T09:00:00+24:00",
        "2026-09-01T09:00:00.Z",
    ];
    for text in refused {
        assert_eq!(parse_rfc3339(text), None, "{text}");
    }
}

#[test]
fn a_date_and_time_outside_the_range_gives_the_nearest_end() {
    let datetime = |year: i16, month: i8, day: i8| date(year, month, day).at(0, 0, 0, 0);
    assert_eq!(from_utc(datetime(9999, 12, 31)), Timestamp::MAX);
    assert_eq!(from_utc(datetime(-9999, 1, 1)), Timestamp::MIN);
    assert_eq!(
        rfc3339(from_utc(datetime(9999, 12, 30))),
        "9999-12-30T00:00:00+00:00"
    );
}
