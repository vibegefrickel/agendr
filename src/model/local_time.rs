//! The instants of a local date and time in one time zone.

use jiff::{
    SignedDuration, Timestamp, ZonedDateTime,
    civil::{self, Date},
    tz::{AmbiguousOffset, TimeZone},
};
use std::{fs, path::Path};

/// The instants of one local time in one zone. A local time in a DST gap has none. A local time
/// in a DST overlap has two.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LocalInstants {
    /// The local time is in a DST gap or out of range.
    None,
    /// The local time has one instant.
    Single(ZonedDateTime),
    /// The local time is in a DST overlap: the earlier and the later instant.
    Ambiguous(ZonedDateTime, ZonedDateTime),
}

impl LocalInstants {
    /// Gives the instant only without a gap or an overlap, so that a caller can refuse both.
    pub fn single(self) -> Option<ZonedDateTime> {
        match self {
            Self::Single(instant) => Some(instant),
            Self::None | Self::Ambiguous(..) => None,
        }
    }

    /// Gives the earlier instant of an overlap, so that a time in a fold takes its first pass.
    pub fn earliest(self) -> Option<ZonedDateTime> {
        match self {
            Self::Single(instant) | Self::Ambiguous(instant, _) => Some(instant),
            Self::None => None,
        }
    }

    /// Gives the later instant of an overlap, so that an end time in a fold takes its last pass.
    pub fn latest(self) -> Option<ZonedDateTime> {
        match self {
            Self::Single(instant) | Self::Ambiguous(_, instant) => Some(instant),
            Self::None => None,
        }
    }
}

/// Maps a local time into a zone. A DST gap gives no instant, so that each caller keeps its own
/// rule for a gap and an overlap.
pub fn resolve(zone: &TimeZone, local: civil::DateTime) -> LocalInstants {
    let ambiguous = zone.to_ambiguous_zoned_datetime(local);
    match ambiguous.offset() {
        AmbiguousOffset::Unambiguous { .. } => ambiguous
            .unambiguous()
            .map_or(LocalInstants::None, LocalInstants::Single),
        AmbiguousOffset::Gap { .. } => LocalInstants::None,
        AmbiguousOffset::Fold { .. } => match (ambiguous.clone().earlier(), ambiguous.later()) {
            (Ok(earlier), Ok(later)) => LocalInstants::Ambiguous(earlier, later),
            _ => LocalInstants::None,
        },
    }
}

/// Gives the first instant of a local day. A day that starts in a gap starts at the end of the
/// gap, and a day that starts in an overlap starts at the earlier midnight.
pub fn start_of_day(zone: &TimeZone, date: Date) -> Option<ZonedDateTime> {
    zone.to_ambiguous_zoned_datetime(date.to_datetime(civil::Time::midnight()))
        .compatible()
        .ok()
}

/// Gives the local date of the last moment of an interval, so that an end at the start of a day
/// belongs to the day before, also after a gap. A zero-length interval keeps its date.
pub fn end_date(zone: &TimeZone, start: Timestamp, end: Timestamp) -> Date {
    let last_moment = if end > start {
        end - SignedDuration::from_nanos(1)
    } else {
        end
    };
    last_moment.to_zoned_datetime(zone.clone()).date()
}

/// The symlink that holds the zone setting of macOS.
const MACHINE_ZONE_LINK: &str = "/etc/localtime";

/// Gives the IANA name of a zone for the helper.
///
/// A zone without a name, for example a POSIX rule in `TZ`, gives the name of the macOS zone
/// setting, as the old zone crate did. Without that setting, the name is `UTC`.
pub fn zone_name(zone: &TimeZone) -> String {
    zone.iana_name()
        .map(str::to_owned)
        .or_else(|| {
            fs::read_link(MACHINE_ZONE_LINK)
                .ok()
                .and_then(|target| name_of_link(&target))
        })
        .unwrap_or_else(|| "UTC".to_owned())
}

/// Gives the IANA name in a link target such as `/var/db/timezone/zoneinfo/Europe/Berlin`, so
/// that the zone setting of macOS gives a name also when `TZ` holds a rule without one.
fn name_of_link(target: &Path) -> Option<String> {
    let (_, name) = target.to_str()?.rsplit_once("zoneinfo/")?;
    TimeZone::get(name).is_ok().then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn a_dst_gap_has_no_instant_and_an_overlap_has_two() {
        let berlin = TimeZone::get("Europe/Berlin").unwrap();
        let gap = resolve(&berlin, date(2026, 3, 29).at(2, 30, 0, 0));
        assert_eq!(gap, LocalInstants::None);
        let fold = resolve(&berlin, date(2026, 10, 25).at(2, 30, 0, 0));
        let earliest = fold.clone().earliest().unwrap();
        let latest = fold.clone().latest().unwrap();
        assert_eq!(earliest.offset().seconds(), 7200);
        assert_eq!(latest.offset().seconds(), 3600);
        assert!(fold.single().is_none());
        let plain = resolve(&berlin, date(2026, 11, 19).at(12, 0, 0, 0));
        assert_eq!(plain.single().unwrap().offset().seconds(), 3600);
    }

    #[test]
    fn a_day_that_starts_in_a_dst_gap_starts_at_one_oclock() {
        let santiago = TimeZone::get("America/Santiago").unwrap();
        let gap = start_of_day(&santiago, date(2026, 9, 6)).unwrap();
        assert_eq!(gap.time(), civil::time(1, 0, 0, 0));
        let start = start_of_day(&santiago, date(2026, 9, 7)).unwrap();
        assert_eq!(start.time(), civil::Time::midnight());
    }

    #[test]
    fn a_day_that_a_long_gap_skips_starts_at_the_end_of_the_gap() {
        let apia = TimeZone::get("Pacific/Apia").unwrap();
        let skipped = start_of_day(&apia, date(2011, 12, 30)).unwrap();
        assert_eq!(skipped.datetime(), date(2011, 12, 31).at(0, 0, 0, 0));
        let before = start_of_day(&apia, date(2011, 12, 29)).unwrap();
        assert_eq!(before.datetime(), date(2011, 12, 29).at(0, 0, 0, 0));
    }

    #[test]
    fn zone_name_gives_the_iana_name() {
        assert_eq!(
            zone_name(&TimeZone::get("Europe/Berlin").unwrap()),
            "Europe/Berlin"
        );
        assert_eq!(zone_name(&TimeZone::UTC), "UTC");
    }

    #[test]
    fn a_link_target_gives_the_name_after_zoneinfo() {
        let name = |target: &str| name_of_link(Path::new(target));
        assert_eq!(
            name("/var/db/timezone/zoneinfo/Europe/Berlin").as_deref(),
            Some("Europe/Berlin")
        );
        assert_eq!(
            name("/usr/share/zoneinfo/America/Santiago").as_deref(),
            Some("America/Santiago")
        );
        assert_eq!(
            name("/var/db/timezone/zoneinfo/UTC").as_deref(),
            Some("UTC")
        );
        assert_eq!(name("/var/db/timezone/zoneinfo/Not/A_Zone"), None);
        assert_eq!(name("/etc/Europe/Berlin"), None);
    }

    #[test]
    fn a_posix_rule_without_a_name_gives_the_name_of_the_machine_setting() {
        // A `TZ` value such as this rule gives a system zone without an IANA name.
        let rule = TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        assert_eq!(rule.iana_name(), None);
        let setting = fs::read_link(MACHINE_ZONE_LINK)
            .ok()
            .and_then(|target| name_of_link(&target));
        // macOS keeps the zone setting as a link into the zone database.
        assert!(setting.is_some(), "{MACHINE_ZONE_LINK} names no zone");
        assert_eq!(Some(zone_name(&rule)), setting);
        assert_eq!(
            Some(zone_name(&TimeZone::fixed(jiff::tz::offset(2)))),
            setting
        );
    }
}
