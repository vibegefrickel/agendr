use super::santiago;
use crate::cli::debug_events::day_range_in;
use jiff::civil::date;

#[test]
fn day_range_starts_a_day_in_a_dst_gap_at_one_oclock() {
    // Chile moves the clocks from 00:00 to 01:00 on the first Sunday after 2 September.
    let (start, end) = day_range_in(&santiago(), date(2026, 9, 6)).unwrap();

    let zone = santiago();
    assert_eq!(start.to_zoned_datetime(zone.clone()).hour(), 1);
    assert_eq!(end.to_zoned_datetime(zone).date(), date(2026, 9, 7));
}

#[test]
fn day_range_ends_the_day_before_a_dst_gap_at_one_oclock() {
    let (_, end) = day_range_in(&santiago(), date(2026, 9, 5)).unwrap();

    assert_eq!(end.to_zoned_datetime(santiago()).hour(), 1);
    assert_eq!(end.to_zoned_datetime(santiago()).date(), date(2026, 9, 6));
}
