//! The days phrase of the insert line: `3 Tage`, `für 3 Tage`, `3 days`, `for 3 days`, and the
//! weeks `2 Wochen`, `for 2 weeks`. The phrase gives an all-day event over that number of days.

use super::phrases::{is_word_of, number, same_word};
use std::ops::RangeInclusive;

/// The words before the number that the phrase takes.
const LEADS: [&str; 2] = ["für", "for"];

/// The words after the number and their length in days. The singular also counts, so that
/// `1 Tag` is a phrase.
const UNITS: [(&str, u32); 8] = [
    ("tag", 1),
    ("tage", 1),
    ("day", 1),
    ("days", 1),
    ("woche", 7),
    ("wochen", 7),
    ("week", 7),
    ("weeks", 7),
];

/// The lengths in days of an all-day event that the phrase gives. One day is a plain all-day
/// event.
const LENGTHS: RangeInclusive<u32> = 1..=366;

/// The days phrase that the lexer found, and its words for the title.
#[derive(Debug)]
pub(super) struct DaysText<'a> {
    /// The number of days, also for a phrase in weeks.
    pub(super) count: u32,
    /// The words of the phrase. They go back into the title when the line also has a time.
    pub(super) words: Vec<&'a str>,
    /// The number of title words before the phrase.
    pub(super) position: usize,
}

/// Reads the days phrase at the start of `words` and gives the number of words that it takes.
/// The number of days is `None` out of range, so that the words of `0 Tage` stay text.
pub(super) fn days_phrase(words: &[&str]) -> Option<(Option<u32>, usize)> {
    let lead = usize::from(words.first().is_some_and(|word| is_word_of(word, &LEADS)));
    let [count, unit, ..] = words.get(lead..)? else {
        return None;
    };
    let count = number(count)?;
    let (_, length) = UNITS.iter().find(|(keyword, _)| same_word(unit, keyword))?;
    let days = count
        .checked_mul(*length)
        .filter(|days| LENGTHS.contains(days));
    Some((days, lead + 2))
}
