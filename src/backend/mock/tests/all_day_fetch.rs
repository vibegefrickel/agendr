use super::*;

#[test]
fn fixture_start_falls_back_to_utc_in_a_dst_gap_or_overlap() {
    let zone = chrono_tz::America::Santiago;
    let at = |year, month, day, hour| {
        NaiveDate::from_ymd_opt(year, month, day)
            .unwrap()
            .and_hms_opt(hour, 0, 0)
            .unwrap()
    };
    // 2024-09-08 00:00 is in the DST gap, 2024-04-06 23:00 occurs twice.
    for naive in [at(2024, 9, 8, 0), at(2024, 4, 6, 23)] {
        assert!(zone.from_local_datetime(&naive).single().is_none());
        assert_eq!(fixture_start(&zone, naive), naive.and_utc());
    }
    // A normal hour converts from local time (UTC-3 in the southern summer).
    assert_eq!(
        fixture_start(&zone, at(2024, 12, 1, 9)),
        Utc.with_ymd_and_hms(2024, 12, 1, 12, 0, 0).unwrap()
    );
}

#[tokio::test]
async fn exposes_trusted_and_legacy_all_day_fixture_metadata() {
    let backend = MockBackend::seeded();
    let events = backend
        .events(
            "2025-01-01T00:00:00Z".parse().unwrap(),
            "2027-01-01T00:00:00Z".parse().unwrap(),
            &[],
        )
        .await
        .unwrap();
    let one_day = events
        .iter()
        .find(|event| event.id == "mock-all-day-one")
        .unwrap();
    assert_eq!(
        one_day.all_day_date_range(),
        Some((
            NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
        ))
    );
    let multi_day = events
        .iter()
        .find(|event| event.id == "mock-all-day-multi")
        .unwrap();
    assert_eq!(
        multi_day.all_day_date_range(),
        Some((
            NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
        ))
    );
    assert_eq!(
        events
            .iter()
            .find(|event| event.id == "mock-all-day-legacy")
            .unwrap()
            .all_day_date_range(),
        None
    );
    assert!(events.iter().any(|event| {
        !event.all_day
            && event.all_day_start_date.is_none()
            && event.all_day_end_date_exclusive.is_none()
    }));
}

/// Gives the IDs of the seeded events in a UTC range.
async fn seeded_ids(start: &str, end: &str) -> Vec<String> {
    MockBackend::seeded()
        .events(start.parse().unwrap(), end.parse().unwrap(), &[])
        .await
        .unwrap()
        .into_iter()
        .map(|event| event.id)
        .collect()
}

#[tokio::test]
async fn all_day_fetch_follows_the_dates_and_not_the_shifted_instants() {
    // The shifted instants cover 2026-09-09, but the trusted dates cover only 2026-09-10.
    let day_before = seeded_ids("2026-09-09T00:00:00Z", "2026-09-10T00:00:00Z").await;
    assert!(
        !day_before.iter().any(|id| id == "mock-all-day-shifted"),
        "{day_before:?}"
    );
    let own_day = seeded_ids("2026-09-10T00:00:00Z", "2026-09-11T00:00:00Z").await;
    assert!(
        own_day.iter().any(|id| id == "mock-all-day-shifted"),
        "{own_day:?}"
    );
}

#[tokio::test]
async fn all_day_fetch_keeps_the_last_local_day_east_of_utc() {
    // A Europe/Berlin day view of 2026-09-10 ends at 22:00 UTC on that date.
    let berlin_day = seeded_ids("2026-09-09T22:00:00Z", "2026-09-10T22:00:00Z").await;
    assert!(
        berlin_day.iter().any(|id| id == "mock-all-day-one"),
        "{berlin_day:?}"
    );
}

#[tokio::test]
async fn all_day_fetch_uses_the_requested_calendar_dates() {
    let request = FetchRequest {
        instant_range: InstantRange {
            start: "2026-09-10T22:00:00Z".parse().unwrap(),
            end: "2026-09-11T22:00:00Z".parse().unwrap(),
        },
        all_day_range: Some(CalendarDateRange {
            start_date: NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
            end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 12).unwrap(),
        }),
    };
    let ids = MockBackend::seeded()
        .fetch_events(request, &[])
        .await
        .unwrap()
        .into_iter()
        .map(|event| event.id)
        .collect::<Vec<_>>();
    // The instants touch 2026-09-10 in UTC, but the requested dates start on 2026-09-11.
    assert!(!ids.iter().any(|id| id == "mock-all-day-one"), "{ids:?}");
    assert!(ids.iter().any(|id| id == "mock-all-day-multi"), "{ids:?}");
}
