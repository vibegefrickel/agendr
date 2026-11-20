//! The text forms of an instant.
//!
//! The cache and the IPC protocol store instants as text, and SQL compares the cache text as
//! strings. These forms are the forms of the date crate before `jiff`, so that the cache and the
//! wire format stay byte-identical.

use jiff::{Timestamp, civil, tz::Offset};

/// Gives the cache text of an instant, for example `2026-11-19T12:00:00+00:00`, so that new
/// rows compare as strings with the rows of the old writer.
pub fn rfc3339(instant: Timestamp) -> String {
    let mut text = date_and_time(instant);
    text.push_str(&auto_fraction(instant));
    text.push_str("+00:00");
    text
}

/// Gives the wire text of an instant, for example `2026-11-19T12:00:00Z`, so that the IPC
/// payloads and the cached event JSON keep their form.
pub fn wire(instant: Timestamp) -> String {
    let mut text = date_and_time(instant);
    text.push_str(&auto_fraction(instant));
    text.push('Z');
    text
}

/// Gives the compact text with nine fraction digits, for example `20261119T120000.000000000Z`,
/// so that the names of the quarantined cache files keep their form.
pub fn compact(instant: Timestamp) -> String {
    let civil = utc_datetime(instant);
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}.{:09}Z",
        civil.year(),
        civil.month(),
        civil.day(),
        civil.hour(),
        civil.minute(),
        civil.second(),
        civil.subsec_nanosecond()
    )
}

/// Reads an instant from the cache text or the wire text. Both forms and every RFC 3339 offset
/// parse, so that the rows of an older writer stay readable.
pub fn parse(text: &str) -> Result<Timestamp, jiff::Error> {
    text.parse()
}

/// Reads an instant in the strict RFC 3339 grammar of the alarm text.
///
/// The grammar is a date, `T`, `t` or a space, a time with seconds, an optional fraction and
/// `Z`, `z` or `+HH:MM`. The `jiff` parser also takes shorter forms, so the shape check keeps
/// the old set of valid texts. A fraction with more than nine digits loses the rest.
pub fn parse_rfc3339(text: &str) -> Option<Timestamp> {
    let bytes = text.as_bytes();
    if !has_date_and_time(bytes) {
        return None;
    }
    let fraction_digits = bytes.get(20..).map_or(0, |rest| {
        rest.iter().take_while(|byte| byte.is_ascii_digit()).count()
    });
    let (end, kept_end) = match bytes.get(19) {
        Some(b'.') if fraction_digits > 0 => (20 + fraction_digits, 20 + fraction_digits.min(9)),
        Some(b'.') => return None,
        _ => (19, 19),
    };
    if !is_offset(bytes.get(end..)?) {
        return None;
    }
    let kept = text.get(..kept_end)?;
    let offset = text.get(end..)?;
    format!("{kept}{offset}").parse().ok()
}

/// Tells whether the text starts with `YYYY-MM-DDTHH:MM:SS`, with `T`, `t` or a space.
fn has_date_and_time(bytes: &[u8]) -> bool {
    let digits = |start: usize, end: usize| {
        bytes
            .get(start..end)
            .is_some_and(|part| part.iter().all(u8::is_ascii_digit))
    };
    let byte_is = |index: usize, expected: &[u8]| {
        bytes.get(index).is_some_and(|byte| expected.contains(byte))
    };
    digits(0, 4)
        && byte_is(4, b"-")
        && digits(5, 7)
        && byte_is(7, b"-")
        && digits(8, 10)
        && byte_is(10, b"Tt ")
        && digits(11, 13)
        && byte_is(13, b":")
        && digits(14, 16)
        && byte_is(16, b":")
        && digits(17, 19)
}

/// Tells whether the text is `Z`, `z` or an offset `+HH:MM` below 24 hours.
fn is_offset(bytes: &[u8]) -> bool {
    let two_digits = |tens: u8, ones: u8| {
        (tens.is_ascii_digit() && ones.is_ascii_digit()).then(|| (tens - b'0') * 10 + (ones - b'0'))
    };
    match bytes {
        [b'Z' | b'z'] => true,
        [
            b'+' | b'-',
            hour_tens,
            hour_ones,
            b':',
            minute_tens,
            minute_ones,
        ] => {
            two_digits(*hour_tens, *hour_ones).is_some_and(|hours| hours < 24)
                && two_digits(*minute_tens, *minute_ones).is_some_and(|minutes| minutes < 60)
        }
        _ => false,
    }
}

/// Gives the date and the time of an instant in UTC, so that the text forms do not depend on a
/// zone.
pub fn utc_datetime(instant: Timestamp) -> civil::DateTime {
    Offset::UTC.to_datetime(instant)
}

/// Gives the instant of a date and a time in UTC, the old `and_utc`.
///
/// A date and time outside the range of `Timestamp` (before -9999-01-02T01:59:59Z or after
/// 9999-12-30T22:00:00Z) gives the nearest end of the range.
pub fn from_utc(datetime: civil::DateTime) -> Timestamp {
    Offset::UTC.to_timestamp(datetime).unwrap_or_else(|_| {
        if datetime.year() > 0 {
            Timestamp::MAX
        } else {
            Timestamp::MIN
        }
    })
}

/// Gives the date and the time of day in UTC without a fraction, the common part of both forms.
fn date_and_time(instant: Timestamp) -> String {
    let civil = utc_datetime(instant);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}",
        civil.year(),
        civil.month(),
        civil.day(),
        civil.hour(),
        civil.minute(),
        civil.second()
    )
}

/// Gives the fraction with 3, 6 or 9 digits, the shortest group that holds every nonzero digit.
/// A whole second has no fraction.
fn auto_fraction(instant: Timestamp) -> String {
    let nanoseconds = utc_datetime(instant).subsec_nanosecond();
    match nanoseconds {
        0 => String::new(),
        _ if nanoseconds % 1_000_000 == 0 => format!(".{:03}", nanoseconds / 1_000_000),
        _ if nanoseconds % 1_000 == 0 => format!(".{:06}", nanoseconds / 1_000),
        _ => format!(".{nanoseconds:09}"),
    }
}

/// The serde form of an instant field: the wire text on write, both forms on read.
pub mod serde_wire {
    use jiff::Timestamp;
    use serde::{Deserialize as _, Deserializer, Serializer};

    /// Writes the wire text, so that the serde output keeps the form of the old writer.
    pub fn serialize<S: Serializer>(instant: &Timestamp, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&super::wire(*instant))
    }

    /// Reads every RFC 3339 form, so that the helper and old cache rows parse.
    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Timestamp, D::Error> {
        Timestamp::deserialize(deserializer)
    }

    /// The serde form of an optional instant field.
    pub mod option {
        use jiff::Timestamp;
        use serde::{Deserialize as _, Deserializer, Serializer};

        /// Writes the wire text or `null`.
        #[expect(
            clippy::ref_option,
            reason = "serde `with` passes a reference to the field"
        )]
        pub fn serialize<S: Serializer>(
            instant: &Option<Timestamp>,
            serializer: S,
        ) -> Result<S::Ok, S::Error> {
            match instant {
                Some(instant) => serializer.serialize_str(&super::super::wire(*instant)),
                None => serializer.serialize_none(),
            }
        }

        /// Reads an instant in every RFC 3339 form, or `null`.
        pub fn deserialize<'de, D: Deserializer<'de>>(
            deserializer: D,
        ) -> Result<Option<Timestamp>, D::Error> {
            Option::<Timestamp>::deserialize(deserializer)
        }
    }
}

#[cfg(test)]
mod tests;
