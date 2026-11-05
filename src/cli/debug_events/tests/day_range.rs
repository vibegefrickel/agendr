use crate::cli::debug_events::day_range_in;
use chrono::{NaiveDate, NaiveTime, TimeZone};
use chrono_tz::America::Santiago;

#[test]
fn day_range_reports_an_error_when_local_midnight_is_in_a_dst_gap() {
    // Chile moves the clocks from 00:00 to 01:00 on the first Sunday after 2 September.
    let change_day = NaiveDate::from_ymd_opt(2026, 9, 6).unwrap();
    assert!(
        Santiago
            .from_local_datetime(&change_day.and_time(NaiveTime::MIN))
            .earliest()
            .is_none(),
        "the test day must have no local midnight"
    );

    let error = day_range_in(&Santiago, change_day).unwrap_err();

    assert_eq!(
        error.to_string(),
        "local midnight of 2026-09-06 does not exist"
    );
}

#[test]
fn day_range_reports_an_error_when_the_next_midnight_is_in_a_dst_gap() {
    let day_before = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();

    let error = day_range_in(&Santiago, day_before).unwrap_err();

    assert_eq!(
        error.to_string(),
        "local midnight of 2026-09-06 does not exist"
    );
}
