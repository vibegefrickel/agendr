use super::*;
use crate::test_time::{berlin, santiago, utc};
use jiff::{SignedDuration, civil::date};

fn item(index: usize, start: u16, end: u16) -> TimelineItem {
    TimelineItem {
        event_index: index,
        start_minute: start,
        end_minute: end,
    }
}

#[test]
fn a_dst_gap_at_midnight_keeps_the_events_of_both_days() {
    let zone = santiago();
    // Chile starts DST at local midnight: 2024-09-08 00:00 does not exist.
    let before = date(2024, 9, 7);
    let change_day = date(2024, 9, 8);
    let local = |date: Date, hour| {
        local_time::resolve(&zone, date.at(hour, 0, 0, 0))
            .single()
            .unwrap()
            .timestamp()
    };
    // 22:00 to 23:00 on the day before the gap.
    let evening = item_for_day_in(
        &zone,
        0,
        local(before, 22),
        local(before, 23),
        false,
        before,
    );
    assert_eq!(evening, Some(item(0, 22 * 60, 23 * 60)));
    // 02:00 to 03:00 on the change day.
    let morning = item_for_day_in(
        &zone,
        1,
        local(change_day, 2),
        local(change_day, 3),
        false,
        change_day,
    );
    assert_eq!(morning, Some(item(1, 2 * 60, 3 * 60)));
    // 22:00 to 02:00 over the gap starts at 01:00, the first valid hour of the change day.
    let overnight = item_for_day_in(
        &zone,
        2,
        local(before, 22),
        local(change_day, 2),
        false,
        change_day,
    );
    assert_eq!(overnight, Some(item(2, 60, 2 * 60)));
}

#[test]
fn local_midnight_in_a_dst_gap_uses_the_first_valid_hour() {
    let zone = santiago();
    // Chile starts DST at local midnight: 2024-09-08 00:00 does not exist.
    let change_day = date(2024, 9, 8);
    assert!(
        local_time::resolve(&zone, change_day.to_datetime(Time::midnight()))
            .earliest()
            .is_none()
    );
    // 01:00 local is UTC-3 on the change day.
    assert_eq!(
        local_midnight_in(&zone, change_day),
        utc(2024, 9, 8, 4, 0, 0)
    );
    // A normal day keeps 00:00 local (UTC-3 in the southern summer).
    assert_eq!(
        local_midnight_in(&zone, date(2024, 12, 1)),
        utc(2024, 12, 1, 3, 0, 0)
    );
}

#[test]
fn a_day_before_a_long_gap_keeps_its_evening() {
    // Samoa skipped all of 2011-12-30: 2011-12-29 24:00 (UTC-10) is 2011-12-31 00:00 (UTC+14).
    let zone = TimeZone::get("Pacific/Apia").unwrap();
    let before = date(2011, 12, 29);
    assert_eq!(
        local_midnight_in(&zone, date(2011, 12, 30)),
        utc(2011, 12, 30, 10, 0, 0)
    );
    // 20:00 to 24:00 local on the day before the gap.
    let party = item_for_day_in(
        &zone,
        0,
        utc(2011, 12, 30, 6, 0, 0),
        utc(2011, 12, 30, 10, 0, 0),
        false,
        before,
    );
    assert_eq!(party, Some(item(0, 20 * 60, MINUTES_PER_DAY)));
}

#[test]
fn an_event_inside_a_dst_overlap_keeps_its_length() {
    // Berlin repeats 02:00 to 03:00 on 2026-10-25: 00:30Z is 02:30+02, 01:15Z is 02:15+01.
    let fold = item_for_day_in(
        &berlin(),
        0,
        utc(2026, 10, 25, 0, 30, 0),
        utc(2026, 10, 25, 1, 15, 0),
        false,
        date(2026, 10, 25),
    );
    assert_eq!(fold, Some(item(0, 150, 195)));
}

#[test]
fn a_zero_length_event_gets_one_minute_on_its_day() {
    let zone = berlin();
    let day = date(2026, 11, 28);
    let ten = utc(2026, 11, 28, 9, 0, 0);
    assert_eq!(
        item_for_day_in(&zone, 0, ten, ten, false, day),
        Some(item(0, 600, 601))
    );
    // At the day start, the event belongs to the new day only.
    let midnight = utc(2026, 11, 27, 23, 0, 0);
    assert_eq!(
        item_for_day_in(&zone, 1, midnight, midnight, false, day),
        Some(item(1, 0, 1))
    );
    assert_eq!(
        item_for_day_in(&zone, 1, midnight, midnight, false, day - 1.day()),
        None
    );
}

#[test]
fn lays_overlapping_events_side_by_side() {
    let layout = layout_overlaps(&[item(0, 9 * 60, 10 * 60), item(1, 9 * 60 + 30, 11 * 60)]);
    assert_eq!(layout.len(), 2);
    assert_eq!(layout[0].columns, 2);
    assert_eq!(layout[1].columns, 2);
    assert_ne!(layout[0].column, layout[1].column);
}

#[test]
fn lets_adjacent_events_reuse_a_column() {
    let layout = layout_overlaps(&[item(0, 9 * 60, 10 * 60), item(1, 10 * 60, 11 * 60)]);
    assert_eq!(layout[0].columns, 1);
    assert_eq!(layout[1].columns, 1);
    assert_eq!(layout[0].column, 0);
    assert_eq!(layout[1].column, 0);
}

#[test]
fn viewport_clips_event_to_visible_rows() {
    let viewport = TimelineViewport {
        start_minute: 8 * 60,
        minutes_per_row: 30,
        rows: 8,
    };
    assert_eq!(
        viewport.rows_for_range(7 * 60 + 30, 9 * 60 + 15),
        Some((0, 3))
    );
    assert_eq!(viewport.rows_for_range(13 * 60, 14 * 60), None);
}

#[test]
fn clips_timed_events_across_midnight_for_each_day() {
    let zone = berlin();
    let day = date(2026, 9, 15);
    let start = local_time::resolve(&zone, day.at(22, 0, 0, 0))
        .single()
        .unwrap()
        .timestamp();
    let end = local_time::resolve(&zone, (day + 1.day()).at(2, 0, 0, 0))
        .single()
        .unwrap()
        .timestamp();
    let item_for_day = |event_index, start, end, all_day, day| {
        item_for_day_in(&zone, event_index, start, end, all_day, day)
    };
    assert_eq!(
        item_for_day(1, start, end, false, day)
            .unwrap()
            .start_minute,
        22 * 60
    );
    assert_eq!(
        item_for_day(1, start, end, false, day).unwrap().end_minute,
        MINUTES_PER_DAY
    );
    assert_eq!(
        item_for_day(1, start, end, false, day + 1.day())
            .unwrap()
            .start_minute,
        0
    );
    assert_eq!(
        item_for_day(1, start, end, false, day + 1.day())
            .unwrap()
            .end_minute,
        2 * 60
    );
}

#[test]
fn the_zone_decides_the_day_and_the_minutes_of_a_timed_item() {
    let start: Timestamp = "2026-01-14T23:00:00Z".parse().unwrap();
    let end = start + SignedDuration::from_hours(2);
    let day = date(2026, 1, 14);
    let next = day + 1.day();
    let item = |zone: &TimeZone, date| {
        item_for_day_in(zone, 3, start, end, false, date)
            .map(|item| (item.start_minute, item.end_minute))
    };
    assert_eq!(item(&TimeZone::UTC, day), Some((23 * 60, MINUTES_PER_DAY)));
    assert_eq!(item(&TimeZone::UTC, next), Some((0, 60)));
    // 23:00 UTC is 00:00 CET of the next day in Berlin.
    assert_eq!(item(&berlin(), day), None);
    assert_eq!(item(&berlin(), next), Some((0, 2 * 60)));
}

#[test]
fn a_timed_item_on_the_spring_dst_day_uses_the_wall_clock_minutes() {
    let zone = berlin();
    let day = date(2026, 3, 29);
    // 01:00 CET is 00:00 UTC, and 04:00 CEST is 02:00 UTC.
    let start: Timestamp = "2026-03-29T00:00:00Z".parse().unwrap();
    let end: Timestamp = "2026-03-29T02:00:00Z".parse().unwrap();
    let item = item_for_day_in(&zone, 0, start, end, false, day).unwrap();
    assert_eq!((item.start_minute, item.end_minute), (60, 4 * 60));
}

#[test]
fn handles_nested_and_chained_overlaps() {
    let layout = layout_overlaps(&[
        item(0, 9 * 60, 10 * 60),
        item(1, 9 * 60 + 15, 9 * 60 + 45),
        item(2, 9 * 60 + 30, 11 * 60),
        item(3, 10 * 60, 10 * 60 + 30),
    ]);
    assert_eq!(layout.len(), 4);
    assert_eq!(layout.iter().map(|item| item.columns).max(), Some(3));
    assert_eq!(layout[3].columns, 3);
}

#[test]
fn all_day_and_reversed_events_get_no_timeline_item() {
    let day = date(2026, 3, 29);
    let start: Timestamp = "2026-03-29T08:00:00Z".parse().unwrap();
    let end = start + SignedDuration::from_hours(1);
    assert!(item_for_day_in(&TimeZone::UTC, 0, start, end, true, day).is_none());
    assert_eq!(
        item_for_day_in(&TimeZone::UTC, 0, start, start, false, day),
        Some(item(0, 480, 481))
    );
    assert!(item_for_day_in(&TimeZone::UTC, 0, end, start, false, day).is_none());
}
