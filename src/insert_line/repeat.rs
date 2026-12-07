//! The repeat phrase of the insert line: `täglich`, `jeden Mo und Do`, `alle 2 Wochen`,
//! `jeden zweiten Tag`, `werktags`, `every month`, `on Mondays`, with an optional count such as
//! `5 mal` or `5x` after it.

use super::phrases::{is_word_of, number, same_word};
use crate::model::{RecurrenceFrequency, RecurrenceRule, weekday_code};
use jiff::civil::{Date, Weekday};

/// The words that give a repeat alone, in both languages.
const ADVERBS: [(&str, RecurrenceFrequency); 8] = [
    ("täglich", RecurrenceFrequency::Daily),
    ("daily", RecurrenceFrequency::Daily),
    ("wöchentlich", RecurrenceFrequency::Weekly),
    ("weekly", RecurrenceFrequency::Weekly),
    ("monatlich", RecurrenceFrequency::Monthly),
    ("monthly", RecurrenceFrequency::Monthly),
    ("jährlich", RecurrenceFrequency::Yearly),
    ("yearly", RecurrenceFrequency::Yearly),
];

/// The words after a count that end the repeat: `5 mal`, `5 times`. `5x` needs no word.
const COUNT_WORDS: [&str; 2] = ["mal", "times"];

/// The letters after a number that make a count in one word.
const COUNT_SUFFIXES: [char; 3] = ['x', 'X', '×'];

/// A unit of a repeat: the singular, the plural and the period.
type Unit = (&'static str, &'static str, RecurrenceFrequency);

/// The words of a weekday: the name, the short name, the plural adverb and the day.
type WeekdayWords = (&'static str, &'static str, &'static str, Weekday);

/// The words of one language. The two languages do not mix in one phrase, so that
/// `every so often` stays text.
struct Language {
    /// The words before a unit, a number or a weekday.
    leads: &'static [&'static str],
    /// The words that start a repeat only before a number, so that `Alle Jahre wieder` and
    /// `alle so müde` stay text.
    number_leads: &'static [&'static str],
    /// The short weekday names need a capital first letter, so that the German `so` and `do`
    /// stay text.
    capital_short_names: bool,
    units: [Unit; 4],
    weekdays: [WeekdayWords; 7],
    /// The word between the last two weekdays of a list.
    link: &'static str,
    /// The word before a plural weekday. `None` means that the plural stands alone.
    plural_lead: Option<&'static str>,
    /// The words after a lead that give the interval 2: `jeden zweiten Tag`, `every other week`.
    ordinals: &'static [&'static str],
    /// The words for Monday to Friday. They stand alone or after a lead.
    workdays: &'static [&'static str],
    /// The words before the weekdays of a weekly interval: `alle 2 Wochen am Montag`.
    day_leads: &'static [&'static str],
}

/// The German repeat words.
const GERMAN: Language = Language {
    leads: &["jeden", "jede", "jedes"],
    number_leads: &["alle"],
    capital_short_names: true,
    units: [
        ("tag", "tage", RecurrenceFrequency::Daily),
        ("woche", "wochen", RecurrenceFrequency::Weekly),
        ("monat", "monate", RecurrenceFrequency::Monthly),
        ("jahr", "jahre", RecurrenceFrequency::Yearly),
    ],
    weekdays: [
        ("montag", "mo", "montags", Weekday::Monday),
        ("dienstag", "di", "dienstags", Weekday::Tuesday),
        ("mittwoch", "mi", "mittwochs", Weekday::Wednesday),
        ("donnerstag", "do", "donnerstags", Weekday::Thursday),
        ("freitag", "fr", "freitags", Weekday::Friday),
        ("samstag", "sa", "samstags", Weekday::Saturday),
        ("sonntag", "so", "sonntags", Weekday::Sunday),
    ],
    link: "und",
    plural_lead: None,
    ordinals: &["zweite", "zweiten"],
    workdays: &["werktags", "mo-fr", "mo–fr"],
    day_leads: &["am"],
};

/// The English repeat words.
const ENGLISH: Language = Language {
    leads: &["every"],
    number_leads: &[],
    capital_short_names: false,
    units: [
        ("day", "days", RecurrenceFrequency::Daily),
        ("week", "weeks", RecurrenceFrequency::Weekly),
        ("month", "months", RecurrenceFrequency::Monthly),
        ("year", "years", RecurrenceFrequency::Yearly),
    ],
    weekdays: [
        ("monday", "mon", "mondays", Weekday::Monday),
        ("tuesday", "tue", "tuesdays", Weekday::Tuesday),
        ("wednesday", "wed", "wednesdays", Weekday::Wednesday),
        ("thursday", "thu", "thursdays", Weekday::Thursday),
        ("friday", "fri", "fridays", Weekday::Friday),
        ("saturday", "sat", "saturdays", Weekday::Saturday),
        ("sunday", "sun", "sundays", Weekday::Sunday),
    ],
    link: "and",
    plural_lead: Some("on"),
    ordinals: &["other"],
    workdays: &["weekdays", "mon-fri", "mon–fri"],
    day_leads: &["on"],
};

/// The repeat that a line gives. The rule needs the first date, so the parser builds it later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Repeat {
    frequency: RecurrenceFrequency,
    interval: u32,
    /// The listed weekdays, Monday first. An empty list means the weekday of the first date.
    days: Vec<Weekday>,
    count: Option<u32>,
}

impl Repeat {
    /// Gives a repeat of every `interval` periods without listed days.
    const fn every(frequency: RecurrenceFrequency, interval: u32) -> Self {
        Self {
            frequency,
            interval,
            days: vec![],
            count: None,
        }
    }

    /// Gives a weekly repeat on the listed days, sorted Monday first without a repeated day.
    fn weekly_on(mut days: Vec<Weekday>) -> Self {
        days.sort_by_key(|day| day.to_monday_zero_offset());
        days.dedup();
        Self {
            days,
            ..Self::every(RecurrenceFrequency::Weekly, 1)
        }
    }

    /// Gives a weekly repeat on Monday to Friday.
    fn workdays() -> Self {
        Self::weekly_on(vec![
            Weekday::Monday,
            Weekday::Tuesday,
            Weekday::Wednesday,
            Weekday::Thursday,
            Weekday::Friday,
        ])
    }

    /// Gives the first date of the event: `date`, or the next listed weekday after it. `EventKit`
    /// always shows the start as an occurrence, so a start on an unlisted day adds one stray
    /// occurrence.
    pub(super) fn first_date(&self, date: Date) -> Date {
        if self.days.is_empty() || self.days.contains(&date.weekday()) {
            return date;
        }
        self.days
            .iter()
            .filter_map(|day| date.nth_weekday(1, *day).ok())
            .min()
            .unwrap_or(date)
    }

    /// Gives the longest event in days that the repeat allows: the period times the interval.
    /// A month counts 28 days, and a year counts 365 days. `EventKit` refuses a longer event with
    /// `EKErrorDurationGreaterThanRecurrence`.
    ///
    /// A weekly repeat on listed days allows at most the smallest gap between two listed days.
    /// The gap from the last day to the first day of the next repeat counts too. Thus two
    /// occurrences never overlap.
    pub(super) fn longest_event_days(&self) -> u32 {
        let period = match self.frequency {
            RecurrenceFrequency::Daily => 1,
            RecurrenceFrequency::Weekly => 7,
            RecurrenceFrequency::Monthly => 28,
            RecurrenceFrequency::Yearly => 365,
        };
        let longest = self.interval.saturating_mul(period);
        let offsets = self
            .days
            .iter()
            .map(|day| u32::from(day.to_monday_zero_offset().unsigned_abs()))
            .collect::<Vec<_>>();
        let (Some(first), Some(last)) = (offsets.first(), offsets.last()) else {
            return longest;
        };
        let wrap = longest.saturating_sub(last - first);
        offsets
            .windows(2)
            .filter_map(|pair| match pair {
                [day, next] => Some(next - day),
                _ => None,
            })
            .fold(wrap, u32::min)
    }

    /// Names the period for a warning: `daily`, `every 2 weeks` with an interval, and the
    /// weekday codes of a list: `weekly on MO, TH`.
    pub(super) fn name(&self) -> String {
        let (adverb, unit) = match self.frequency {
            RecurrenceFrequency::Daily => ("daily", "days"),
            RecurrenceFrequency::Weekly => ("weekly", "weeks"),
            RecurrenceFrequency::Monthly => ("monthly", "months"),
            RecurrenceFrequency::Yearly => ("yearly", "years"),
        };
        let period = if self.interval == 1 {
            adverb.into()
        } else {
            format!("every {} {unit}", self.interval)
        };
        if self.days.len() < 2 {
            return period;
        }
        let days = self
            .days
            .iter()
            .map(|day| weekday_code(*day))
            .collect::<Vec<_>>();
        format!("{period} on {}", days.join(", "))
    }

    /// Builds the rule. A weekly repeat without listed days repeats on the weekday of the
    /// first date. The editor needs at least one weekday.
    pub(super) fn rule(&self, first_date: Date) -> RecurrenceRule {
        let days_of_week = match (self.frequency, self.days.as_slice()) {
            (RecurrenceFrequency::Weekly, []) => vec![weekday_code(first_date.weekday()).into()],
            (_, days) => days.iter().map(|day| weekday_code(*day).into()).collect(),
        };
        RecurrenceRule {
            frequency: self.frequency,
            interval: self.interval,
            days_of_week,
            occurrence_count: self.count,
            end_date: None,
        }
    }
}

/// A repeat phrase that the lexer found.
#[derive(Debug)]
pub(super) struct RepeatText {
    /// The repeat. It is `None` for an interval of 0, so that the words of `alle 0 Wochen` stay
    /// text.
    pub(super) repeat: Option<Repeat>,
    /// The number of words of the phrase, with the count.
    pub(super) taken: usize,
    /// The phrase starts without a lead (`daily`, `montags`). Such a word is a repeat only at
    /// the end of its part, so that `Daily Standup` stays a title.
    pub(super) standalone: bool,
}

/// Reads the repeat phrase at the start of `words` with the count after it.
pub(super) fn repeat_phrase(words: &[&str]) -> Option<RepeatText> {
    let (mut repeat, mut taken) = adverb(words)
        .or_else(|| GERMAN.phrase(words))
        .or_else(|| ENGLISH.phrase(words))?;
    if let Some(repeat) = &mut repeat
        && let Some((count, count_taken)) = words.get(taken..).and_then(count_phrase)
        && count > 0
    {
        repeat.count = Some(count);
        taken += count_taken;
    }
    let standalone = !words
        .first()
        .is_some_and(|word| GERMAN.is_lead(word) || ENGLISH.is_lead(word));
    Some(RepeatText {
        repeat,
        taken,
        standalone,
    })
}

/// Tells if `word` is a lead such as `jeden` or `every`. A repeat with such a lead ends a
/// calendar name, so that `im Kalender Antje jeden Mo` repeats.
pub(super) fn is_repeat_lead(word: &str) -> bool {
    [GERMAN, ENGLISH]
        .iter()
        .any(|language| is_word_of(word, language.leads) || is_word_of(word, language.number_leads))
}

/// Reads a count at the start of `words`: `5 mal`, `5 times` or `5x`. Only the repeat phrase
/// uses the count. Elsewhere, the lexer keeps its words as text, so `5 mal` is no time.
pub(super) fn count_phrase(words: &[&str]) -> Option<(u32, usize)> {
    let first = words.first()?;
    if let Some(count) = first.strip_suffix(COUNT_SUFFIXES).and_then(number) {
        return Some((count, 1));
    }
    let [count, word, ..] = words else {
        return None;
    };
    let count = number(count)?;
    is_word_of(word, &COUNT_WORDS).then_some((count, 2))
}

/// Reads a word that gives a repeat alone, such as `täglich`.
fn adverb(words: &[&str]) -> Option<(Option<Repeat>, usize)> {
    let word = words.first()?;
    ADVERBS
        .iter()
        .find(|(keyword, _)| same_word(word, keyword))
        .map(|(_, frequency)| (Some(Repeat::every(*frequency, 1)), 1))
}

/// Tells if a weekday word is the name or the short name, or the plural adverb.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Single,
    Plural,
}

impl Language {
    /// Tells if `word` is a lead of this language, also the lead of the plural weekdays.
    fn is_lead(&self, word: &str) -> bool {
        is_word_of(word, self.leads)
            || is_word_of(word, self.number_leads)
            || self.plural_lead.is_some_and(|lead| same_word(word, lead))
    }

    /// Reads a repeat of this language: a lead with its rest, the workdays, or the plural
    /// weekdays.
    fn phrase(&self, words: &[&str]) -> Option<(Option<Repeat>, usize)> {
        let (lead, rest) = words.split_first()?;
        if is_word_of(lead, self.leads) {
            return self
                .after_lead(rest)
                .map(|(repeat, taken)| (repeat, taken + 1));
        }
        if is_word_of(lead, self.number_leads) {
            let (first, rest) = rest.split_first()?;
            return self
                .interval(number(first)?, rest)
                .map(|(repeat, taken)| (repeat, taken + 1));
        }
        if is_word_of(lead, self.workdays) {
            return Some((Some(Repeat::workdays()), 1));
        }
        let (days_words, lead_taken) = match self.plural_lead {
            None => (words, 0),
            Some(plural_lead) if same_word(lead, plural_lead) => (rest, 1),
            Some(_) => return None,
        };
        if days_words
            .first()
            .is_some_and(|word| is_word_of(word, self.workdays))
        {
            return Some((Some(Repeat::workdays()), lead_taken + 1));
        }
        let (days, taken) = self.weekday_list(days_words, Form::Plural)?;
        Some((Some(Repeat::weekly_on(days)), lead_taken + taken))
    }

    /// Reads the words after a lead: a number or an ordinal with a unit, a unit, the workdays
    /// or a list of weekdays.
    fn after_lead(&self, words: &[&str]) -> Option<(Option<Repeat>, usize)> {
        let (first, rest) = words.split_first()?;
        let ordinal = || is_word_of(first, self.ordinals).then_some(2);
        if let Some(interval) = number(first).or_else(ordinal) {
            return self.interval(interval, rest);
        }
        if let Some(frequency) = self.unit(first) {
            return Some((Some(Repeat::every(frequency, 1)), 1));
        }
        if is_word_of(first, self.workdays) {
            return Some((Some(Repeat::workdays()), 1));
        }
        let (days, taken) = self.weekday_list(words, Form::Single)?;
        Some((Some(Repeat::weekly_on(days)), taken))
    }

    /// Reads the unit after an interval and gives the repeat with the two words. An interval of
    /// 0 gives no repeat, so that its words stay text.
    fn interval(&self, interval: u32, words: &[&str]) -> Option<(Option<Repeat>, usize)> {
        let frequency = words.first().and_then(|word| self.unit(word))?;
        let mut repeat = (interval > 0).then(|| Repeat::every(frequency, interval));
        // A weekly interval takes its weekdays, else `on Monday` goes into the title.
        let days = (frequency == RecurrenceFrequency::Weekly)
            .then(|| self.interval_days(words.get(1..).unwrap_or_default()))
            .flatten();
        let Some((days, taken)) = days else {
            return Some((repeat, 2));
        };
        if let Some(repeat) = &mut repeat {
            repeat.days = Repeat::weekly_on(days).days;
        }
        Some((repeat, 2 + taken))
    }

    /// Reads the weekdays after a weekly interval, with or without a lead: `on Monday`,
    /// `on Mondays`, `montags`, `am Mo und Do`.
    fn interval_days(&self, words: &[&str]) -> Option<(Vec<Weekday>, usize)> {
        let lead = usize::from(
            words
                .first()
                .is_some_and(|word| is_word_of(word, self.day_leads)),
        );
        let rest = words.get(lead..).unwrap_or_default();
        self.weekday_list(rest, Form::Plural)
            .or_else(|| self.weekday_list(rest, Form::Single))
            .map(|(days, taken)| (days, lead + taken))
    }

    /// Gives the period of a unit word in the singular or the plural.
    fn unit(&self, word: &str) -> Option<RecurrenceFrequency> {
        self.units
            .iter()
            .find(|(singular, plural, _)| same_word(word, singular) || same_word(word, plural))
            .map(|(_, _, frequency)| *frequency)
    }

    /// Gives the day of a weekday word. A comma after the word belongs to the list.
    fn weekday(&self, word: &str, form: Form) -> Option<Weekday> {
        let word = word.strip_suffix(',').unwrap_or(word);
        self.weekdays
            .iter()
            .find(|(name, short, plural, _)| match form {
                Form::Single => same_word(word, name) || self.short_name(word, short),
                Form::Plural => same_word(word, plural),
            })
            .map(|(_, _, _, day)| *day)
    }

    /// Tells if `word` is the short weekday name `short`. With `capital_short_names`, the first
    /// letter must be a capital, so `Mo` and `MO` match and `mo` does not.
    fn short_name(&self, word: &str, short: &str) -> bool {
        same_word(word, short)
            && (!self.capital_short_names || word.chars().next().is_some_and(char::is_uppercase))
    }

    /// Reads a list of weekdays such as `Mo, Mi und Fr` and gives the days and the number of
    /// words that it takes. A comma or the link word joins two days.
    fn weekday_list(&self, words: &[&str], form: Form) -> Option<(Vec<Weekday>, usize)> {
        let mut days = vec![self.weekday(words.first()?, form)?];
        let mut taken = 1;
        loop {
            let rest = words.get(taken..).unwrap_or_default();
            if let [link, next, ..] = rest
                && same_word(link, self.link)
                && let Some(day) = self.weekday(next, form)
            {
                days.push(day);
                taken += 2;
            } else if let Some(day) = rest.first().and_then(|next| self.weekday(next, form))
                && words
                    .get(taken - 1)
                    .is_some_and(|previous| previous.ends_with(','))
            {
                days.push(day);
                taken += 1;
            } else {
                return Some((days, taken));
            }
        }
    }
}
