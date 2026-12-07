//! The zones and the instants that the unit tests of several modules share.

use jiff::{
    Timestamp, ZonedDateTime,
    civil::{DateTime, date},
    tz::TimeZone,
};

/// Gives the zone of the fixed clock of the tests.
pub(crate) fn berlin() -> TimeZone {
    TimeZone::get("Europe/Berlin").unwrap()
}

/// Gives a zone with a DST gap at midnight, so that a day can start at 01:00.
pub(crate) fn santiago() -> TimeZone {
    TimeZone::get("America/Santiago").unwrap()
}

/// Gives the instant of a UTC date and time.
pub(crate) fn utc(year: i16, month: i8, day: i8, hour: i8, minute: i8, second: i8) -> Timestamp {
    zoned(
        &TimeZone::UTC,
        date(year, month, day).at(hour, minute, second, 0),
    )
    .timestamp()
}

/// Gives the instant of a local date and time in `zone`.
///
/// A local time in a gap or an overlap fails the test.
pub(crate) fn zoned(zone: &TimeZone, local: DateTime) -> ZonedDateTime {
    zone.to_ambiguous_zoned_datetime(local)
        .unambiguous()
        .unwrap()
}

/// Fetches the events of an instant range, the way the unit tests ask for them.
pub(crate) trait EventsInRange: crate::backend::CalendarBackend {
    /// Fetches the events between two instants with no all-day dates.
    async fn events(
        &self,
        start: Timestamp,
        end: Timestamp,
        calendar_ids: &[String],
    ) -> Result<Vec<crate::model::Event>, crate::backend::BackendError> {
        let request = crate::model::FetchRequest {
            instant_range: crate::model::InstantRange { start, end },
            all_day_range: None,
        };
        self.fetch_events(request, calendar_ids).await
    }
}

impl<T: crate::backend::CalendarBackend + ?Sized> EventsInRange for T {}
