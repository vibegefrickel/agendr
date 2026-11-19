use super::santiago;
use crate::cli::debug_events::day_range_in;
use agendr::model::local_time;
use jiff::civil::{Time, date};

#[test]
fn day_range_reports_an_error_when_local_midnight_is_in_a_dst_gap() {
    // Chile moves the clocks from 00:00 to 01:00 on the first Sunday after 2 September.
    let change_day = date(2026, 9, 6);
    assert!(
        local_time::resolve(&santiago(), change_day.to_datetime(Time::midnight()))
            .earliest()
            .is_none(),
        "the test day must have no local midnight"
    );

    let error = day_range_in(&santiago(), change_day).unwrap_err();

    assert_eq!(
        error.to_string(),
        "local midnight of 2026-09-06 does not exist"
    );
}

#[test]
fn day_range_reports_an_error_when_the_next_midnight_is_in_a_dst_gap() {
    let day_before = date(2026, 9, 5);

    let error = day_range_in(&santiago(), day_before).unwrap_err();

    assert_eq!(
        error.to_string(),
        "local midnight of 2026-09-06 does not exist"
    );
}
