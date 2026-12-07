//! The keyword tables of the insert line and the time phrase. The keywords match whole words
//! without case, so `Internet` does not start a location.

use super::time::{Clock, time_range};
use tuilibr::time::{ClockWord, Meridiem};

/// The phrases that start a calendar name. Each has a preposition, so that `Kalender kaufen`
/// stays a title. The lexer checks them before the location phrase `im`.
const CALENDAR: [[&str; 2]; 3] = [["im", "kalender"], ["in", "kalender"], ["in", "calendar"]];

/// The words that start a location. Before a clock shape, `at` starts a time instead.
const LOCATION: [&str; 4] = ["im", "in", "bei", "at"];

/// The words that end a location. They go to the title with the words after them.
const TITLE_LINKS: [&str; 2] = ["mit", "with"];

/// The words before a start that need an end, so that `Geschenk von 3 Kollegen` stays text.
const RANGE_LEADS: [&str; 2] = ["von", "from"];

/// The words before a clock shape that make it a time, with or without an end.
const CLOCK_LEADS: [&str; 2] = ["um", "at"];

/// The words between the start and the end. Without a lead and after the first word, one end
/// needs a colon or `Uhr`, so that `Bring 2 to 3 bottles` stays text.
const WORD_LINKS: [&str; 2] = ["bis", "to"];

/// The dashes between the start and the end. A dash range is always a time.
const DASH_LINKS: [&str; 2] = ["-", "–"];

/// The word after a clock shape that makes it a time.
const HOUR: &str = "uhr";

/// The start text and the optional end text of a time phrase.
pub(super) type TimeText<'a> = (Clock<'a>, Option<Clock<'a>>);

/// Tells if `word` is one of the keywords. The keywords are ASCII, so an ASCII comparison
/// without case is enough.
fn is_one_of(word: &str, keywords: &[&str]) -> bool {
    keywords
        .iter()
        .any(|keyword| word.eq_ignore_ascii_case(keyword))
}

/// Tells if `word` is `keyword` without case. The keyword is lowercase. The comparison is per
/// character, so that `TÄGLICH` matches `täglich`.
pub(super) fn same_word(word: &str, keyword: &str) -> bool {
    word.chars()
        .flat_map(char::to_lowercase)
        .eq(keyword.chars())
}

/// Tells if `word` is one of the lowercase keywords, with umlauts.
pub(super) fn is_word_of(word: &str, keywords: &[&str]) -> bool {
    keywords.iter().any(|keyword| same_word(word, keyword))
}

/// Reads a word of ASCII digits as a number. A word with another character is no number.
pub(super) fn number(word: &str) -> Option<u32> {
    (!word.is_empty() && word.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| word.parse().ok())
        .flatten()
}

/// Gives the number of words of the calendar phrase at the start of `words`.
pub(super) fn calendar_phrase(words: &[&str]) -> Option<usize> {
    CALENDAR
        .iter()
        .find(|phrase| {
            words.len() >= phrase.len()
                && phrase
                    .iter()
                    .zip(words)
                    .all(|(keyword, word)| word.eq_ignore_ascii_case(keyword))
        })
        .map(|phrase| phrase.len())
}

/// Tells if `word` starts a location, so that the lexer needs no table of its own.
pub(super) fn starts_location(word: &str) -> bool {
    is_one_of(word, &LOCATION)
}

/// Tells if `word` ends a location, so that `in Berlin mit Ada` keeps "mit Ada" in the title.
pub(super) fn ends_location(word: &str) -> bool {
    is_one_of(word, &TITLE_LINKS)
}

/// Counts the `Uhr` after a clock shape, so that the phrase takes it.
fn hour_word(word: Option<&&str>) -> usize {
    usize::from(word.is_some_and(|word| word.eq_ignore_ascii_case(HOUR)))
}

/// Takes the `am` or `pm` word after a clock word that has none of its own. The hour must be
/// 1 to 12, so that `14 am Bahnhof` stays German text.
fn spoken_meridiem(shape: &str, word: Option<&&str>) -> Option<Meridiem> {
    let clock = ClockWord::parse(shape)?;
    if clock.meridiem.is_some() || !(1..=12).contains(&clock.hour) {
        return None;
    }
    Meridiem::parse(word?)
}

/// Reads the time phrase at the start of `words` and gives the number of words that it takes.
/// A clock shape with a colon, `am`, `pm`, `Uhr`, `um`, `at` or a range dash is a time anywhere.
/// A bare hour is a time only at the start of the line, so `Raum 3` stays text. After a bare
/// hour, a spoken `am` or `pm` needs the start of the line or `um`, `at`, `von` or `from`. Thus
/// `3 am Bahnhof` stays German. A spoken `am` counts only when the phrase ends the line, so that
/// every German line with `am` keeps its meaning. A spoken `pm` counts anywhere, as in
/// `tuilibr::time::Spoken`.
pub(super) fn time_phrase<'a>(words: &[&'a str], first: bool) -> Option<(TimeText<'a>, usize)> {
    let result = time_phrase_with(words, first, true)?;
    let ((start, end), taken) = result;
    let spoken_am = [Some(start), end]
        .into_iter()
        .flatten()
        .any(|clock| clock.spoken == Some(Meridiem::Am));
    if spoken_am && taken != words.len() {
        return time_phrase_with(words, first, false);
    }
    Some(result)
}

/// Reads the time phrase as `time_phrase` does. `am_allowed` switches the spoken `am` word on or
/// off.
fn time_phrase_with<'a>(
    words: &[&'a str],
    first: bool,
    am_allowed: bool,
) -> Option<(TimeText<'a>, usize)> {
    let first_word = words.first()?;
    let range_lead = is_one_of(first_word, &RANGE_LEADS);
    let lead = range_lead || is_one_of(first_word, &CLOCK_LEADS);
    let mut taken = usize::from(lead);
    let start_word = words.get(taken)?;
    let (start, mut end) = time_range(start_word)?;
    taken += 1;
    let start_hour = hour_word(words.get(taken));
    taken += start_hour;
    let mut start_marked = start_word.contains(':')
        || start_hour > 0
        || ClockWord::parse(start).is_some_and(|word| word.meridiem.is_some());
    let mut start_clock = Clock {
        text: start,
        spoken: None,
    };
    if end.is_none() && start_hour == 0 && (lead || first || start_marked) {
        start_clock.spoken = spoken_meridiem(start, words.get(taken))
            .filter(|meridiem| am_allowed || *meridiem == Meridiem::Pm);
        taken += usize::from(start_clock.spoken.is_some());
        start_marked |= start_clock.spoken.is_some();
    }
    let mut end_clock = end.map(|text| Clock { text, spoken: None });
    if end.is_none()
        && let Some([link, shape, rest @ ..]) = words.get(taken..)
        && ClockWord::parse(shape).is_some()
    {
        let end_hour = hour_word(rest.first());
        let start_has_meridiem = start_clock.spoken.is_some()
            || ClockWord::parse(start).is_some_and(|word| word.meridiem.is_some());
        // A spoken `am` after the end is German text unless the start has `am` or `pm` too.
        let spoken = spoken_meridiem(shape, rest.first().filter(|_| end_hour == 0))
            .filter(|meridiem| *meridiem == Meridiem::Pm || (am_allowed && start_has_meridiem));
        let end_marked = shape.contains(':')
            || end_hour > 0
            || spoken.is_some()
            || ClockWord::parse(shape).is_some_and(|word| word.meridiem.is_some());
        if is_one_of(link, &DASH_LINKS)
            || (is_one_of(link, &WORD_LINKS) && (lead || first || start_marked || end_marked))
        {
            end = Some(*shape);
            end_clock = Some(Clock {
                text: shape,
                spoken,
            });
            taken += 2 + end_hour + usize::from(spoken.is_some());
        }
    }
    let time = if range_lead {
        end.is_some()
    } else {
        lead || end.is_some() || start_marked || first
    };
    time.then_some(((start_clock, end_clock), taken))
}
