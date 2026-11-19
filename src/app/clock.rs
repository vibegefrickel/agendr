//! The time source of the app and its time zone.

use jiff::{Timestamp, ZonedDateTime, civil::Date, tz::TimeZone};
use std::time::Instant;

/// The time source of the app. A fixed instant makes the renders and the tests independent of
/// the wall clock.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Clock {
    /// The system clock in the zone of the machine.
    #[default]
    System,
    /// One fixed instant in one named zone. The instant never moves.
    Fixed(ZonedDateTime),
}

impl Clock {
    /// Gives the zone of the clock, so that every date calculation of the app uses the same zone.
    pub fn zone(&self) -> TimeZone {
        match self {
            Self::System => TimeZone::system(),
            Self::Fixed(instant) => instant.time_zone().clone(),
        }
    }

    /// Gives the current time in the zone of the clock, so that every reader of the time uses the
    /// same source.
    pub fn zoned_now(&self) -> ZonedDateTime {
        match self {
            Self::System => Timestamp::now().to_zoned_datetime(TimeZone::system()),
            Self::Fixed(instant) => instant.clone(),
        }
    }

    /// Gives the current date in the zone of the clock, so that the today marker and the today
    /// keys agree.
    pub fn today(&self) -> Date {
        self.zoned_now().date()
    }

    /// Gives a monotonic mark on the system clock only, so that a wall clock jump cannot
    /// extend a timeout and a fixed clock stays deterministic.
    pub fn monotonic(&self) -> Option<Instant> {
        match self {
            Self::System => Some(Instant::now()),
            Self::Fixed(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{model::local_time, test_time::berlin};
    use jiff::{SignedDuration, civil::date};

    #[test]
    fn named_zone_keeps_the_offset_across_dst() {
        let winter = date(2026, 1, 15)
            .at(12, 0, 0, 0)
            .to_zoned_datetime(berlin())
            .unwrap();
        let summer = &winter + SignedDuration::from_hours(180 * 24);
        assert_eq!(winter.offset().seconds(), 3600);
        assert_eq!(summer.offset().seconds(), 7200);
        assert_eq!(summer.time_zone(), &berlin());
        assert_eq!(berlin().iana_name(), Some("Europe/Berlin"));
    }

    #[test]
    fn named_zone_reports_a_dst_gap() {
        let gap = date(2026, 3, 29).at(2, 30, 0, 0);
        assert!(local_time::resolve(&berlin(), gap).earliest().is_none());
    }

    #[test]
    fn system_clock_uses_the_machine_zone() {
        assert_eq!(Clock::System.zone(), TimeZone::system());
        let instant: Timestamp = "2026-06-01T12:00:00Z".parse().unwrap();
        assert_eq!(
            instant.to_zoned_datetime(Clock::System.zone()).datetime(),
            instant.to_zoned_datetime(TimeZone::system()).datetime()
        );
    }

    #[test]
    fn fixed_clock_gives_its_instant_its_zone_and_its_date() {
        let instant = date(2026, 11, 19)
            .at(0, 30, 0, 0)
            .to_zoned_datetime(berlin())
            .unwrap();
        let clock = Clock::Fixed(instant.clone());
        assert_eq!(clock.zone(), berlin());
        assert_eq!(clock.zoned_now(), instant);
        // 00:30 in Berlin is still the 18th in UTC, and the clock gives the Berlin date.
        assert_eq!(clock.today(), date(2026, 11, 19));
        assert!(clock.monotonic().is_none());
        assert!(Clock::System.monotonic().is_some());
    }
}
