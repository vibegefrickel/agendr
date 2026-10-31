//! The time source of the app and its time zone.

use crate::model::NamedTimeZone;
use chrono::{
    DateTime, FixedOffset, Local, MappedLocalTime, NaiveDate, NaiveDateTime, Offset, TimeZone, Utc,
};
use chrono_tz::Tz;
use std::{fmt, time::Instant};

/// The time source of the app. A fixed instant makes renders and tests independent of the wall clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Clock {
    /// The system clock in the zone of the machine.
    #[default]
    System,
    /// One fixed instant in one named zone. The instant never moves.
    Fixed(DateTime<Tz>),
}

impl Clock {
    /// Gives the zone of the clock, so that every date calculation of the app uses the same zone.
    pub fn zone(self) -> ClockZone {
        match self {
            Self::System => ClockZone::Machine,
            Self::Fixed(instant) => ClockZone::Named(instant.timezone()),
        }
    }

    /// Gives the current time in the zone of the clock, so every reader of the time uses the same source.
    pub fn zoned_now(self) -> DateTime<ClockZone> {
        match self {
            Self::System => Utc::now().with_timezone(&ClockZone::Machine),
            Self::Fixed(instant) => instant.with_timezone(&self.zone()),
        }
    }

    /// Gives the current instant in the zone of the machine. Only `src/app/quick_add.rs` reads
    /// it. Delete it when Quick Add reads `zoned_now`.
    pub fn now(self) -> DateTime<Local> {
        self.zoned_now().with_timezone(&Local)
    }

    /// Gives the current date in the zone of the clock, so the today marker and the today keys agree.
    pub fn today(self) -> NaiveDate {
        self.zoned_now().date_naive()
    }

    /// Gives a monotonic mark on the system clock only, so that a wall clock jump cannot
    /// extend a timeout and a fixed clock stays deterministic.
    pub fn monotonic(self) -> Option<Instant> {
        match self {
            Self::System => Some(Instant::now()),
            Self::Fixed(_) => None,
        }
    }
}

/// The zone of the app clock. One type covers the machine zone and a named zone, so that the
/// views and the layouts need no generic zone parameter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockZone {
    /// The zone of the machine. Only `Clock::System` uses it.
    Machine,
    /// One IANA zone, for example `Europe/Berlin`.
    Named(Tz),
}

/// The offset of a `ClockZone`. It keeps its zone, so that date arithmetic stays in that zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockOffset {
    zone: ClockZone,
    fixed: FixedOffset,
}

impl Offset for ClockOffset {
    fn fix(&self) -> FixedOffset {
        self.fixed
    }
}

impl fmt::Display for ClockOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.fixed, f)
    }
}

impl ClockZone {
    /// Wraps a fixed offset, so that both variants give the same offset type.
    fn offset(self, fixed: FixedOffset) -> ClockOffset {
        ClockOffset { zone: self, fixed }
    }
}

impl TimeZone for ClockZone {
    type Offset = ClockOffset;

    fn from_offset(offset: &ClockOffset) -> Self {
        offset.zone
    }

    fn offset_from_local_date(&self, local: &NaiveDate) -> MappedLocalTime<ClockOffset> {
        match self {
            Self::Machine => Local
                .offset_from_local_date(local)
                .map(|fixed| self.offset(fixed)),
            Self::Named(zone) => zone
                .offset_from_local_date(local)
                .map(|offset| self.offset(offset.fix())),
        }
    }

    fn offset_from_local_datetime(&self, local: &NaiveDateTime) -> MappedLocalTime<ClockOffset> {
        match self {
            Self::Machine => Local
                .offset_from_local_datetime(local)
                .map(|fixed| self.offset(fixed)),
            Self::Named(zone) => zone
                .offset_from_local_datetime(local)
                .map(|offset| self.offset(offset.fix())),
        }
    }

    fn offset_from_utc_date(&self, utc: &NaiveDate) -> ClockOffset {
        match self {
            Self::Machine => self.offset(Local.offset_from_utc_date(utc)),
            Self::Named(zone) => self.offset(zone.offset_from_utc_date(utc).fix()),
        }
    }

    fn offset_from_utc_datetime(&self, utc: &NaiveDateTime) -> ClockOffset {
        match self {
            Self::Machine => self.offset(Local.offset_from_utc_datetime(utc)),
            Self::Named(zone) => self.offset(zone.offset_from_utc_datetime(utc).fix()),
        }
    }
}

impl NamedTimeZone for ClockZone {
    fn iana_name(&self) -> String {
        match self {
            Self::Machine => Local.iana_name(),
            Self::Named(zone) => zone.iana_name(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn named_zone_keeps_the_offset_across_dst() {
        let zone = ClockZone::Named(chrono_tz::Europe::Berlin);
        let winter = zone.with_ymd_and_hms(2026, 1, 15, 12, 0, 0).unwrap();
        let summer = winter + chrono::Duration::days(180);
        assert_eq!(winter.offset().fix().local_minus_utc(), 3600);
        assert_eq!(summer.offset().fix().local_minus_utc(), 7200);
        assert_eq!(summer.timezone(), zone);
        assert_eq!(zone.iana_name(), "Europe/Berlin");
    }

    #[test]
    fn named_zone_reports_a_dst_gap() {
        let zone = ClockZone::Named(chrono_tz::Europe::Berlin);
        let gap = NaiveDate::from_ymd_opt(2026, 3, 29)
            .unwrap()
            .and_hms_opt(2, 30, 0)
            .unwrap();
        assert!(zone.from_local_datetime(&gap).earliest().is_none());
    }

    #[test]
    fn system_clock_uses_the_machine_zone() {
        assert_eq!(Clock::System.zone(), ClockZone::Machine);
        let instant = Utc.with_ymd_and_hms(2026, 6, 1, 12, 0, 0).unwrap();
        assert_eq!(
            instant.with_timezone(&ClockZone::Machine).naive_local(),
            instant.with_timezone(&Local).naive_local()
        );
    }
}
