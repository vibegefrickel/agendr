//! The places where a word can break when it is wider than its row. agendr has no dictionary.
//! A rule for syllables finds breaks that work for German and English words: a break goes
//! before the last consonant (or the consonant group) between two vowels. A compound word can
//! get an odd break, for example `Kalende-rübersicht`.

/// The vowels of German and English words, also with accents.
const VOWELS: &str = "aeiouyäöüàáâéèêëíìîïóòôúùû";

/// The consonant groups that start a syllable together, the longest first.
const ONSETS: [&str; 26] = [
    "schr", "schl", "schm", "schn", "schw", "spr", "str", "sch", "ch", "ck", "ph", "th", "sh",
    "wh", "wr", "pr", "br", "tr", "dr", "kr", "gr", "fr", "pl", "bl", "kl", "fl",
];

/// One place where a word can break.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Break {
    /// The number of characters before the break.
    pub(super) at: usize,
    /// Tells whether the head of the word needs an added `-`.
    pub(super) hyphen: bool,
}

/// Tells whether a character is a vowel.
fn is_vowel(character: char) -> bool {
    character.to_lowercase().all(|lower| VOWELS.contains(lower))
}

/// Tells whether a character is a consonant: a letter that is not a vowel.
fn is_consonant(character: char) -> bool {
    character.is_alphabetic() && !is_vowel(character)
}

/// Gives the characters of the consonants that go to the next syllable: the longest onset
/// group at the end of the run, else its last consonant.
fn onset_length(run: &[char]) -> usize {
    let lower = run
        .iter()
        .flat_map(|character| character.to_lowercase())
        .collect::<String>();
    ONSETS
        .iter()
        .find(|onset| lower.ends_with(*onset))
        .map_or(1, |onset| onset.chars().count().min(run.len()))
}

/// Gives the breaks of a word from the start to the end. A break after a `-` or a `/` in the
/// word needs no added `-`. A syllable break leaves at least two characters on each side.
pub(super) fn break_points(word: &str) -> Vec<Break> {
    let characters = word.chars().collect::<Vec<_>>();
    let count = characters.len();
    let mut breaks = (1..count)
        .filter(|&at| matches!(characters[at - 1], '-' | '/'))
        .map(|at| Break { at, hyphen: false })
        .collect::<Vec<_>>();
    let mut at = 1;
    while at < count {
        if !is_vowel(characters[at - 1]) || !is_consonant(characters[at]) {
            at += 1;
            continue;
        }
        let start = at;
        while at < count && is_consonant(characters[at]) {
            at += 1;
        }
        if at < count && is_vowel(characters[at]) {
            let split = at - onset_length(&characters[start..at]);
            if split >= 2 && count - split >= 2 {
                breaks.push(Break {
                    at: split,
                    hyphen: true,
                });
            }
        }
    }
    breaks.sort_by_key(|point| point.at);
    breaks.dedup_by_key(|point| point.at);
    breaks
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Writes the word with a `|` at each break, so that a test reads like a dictionary.
    fn marked(word: &str) -> String {
        let breaks = break_points(word);
        word.chars()
            .enumerate()
            .flat_map(|(index, character)| {
                let mark = breaks.iter().any(|point| point.at == index && index > 0);
                mark.then_some('|').into_iter().chain([character])
            })
            .collect()
    }

    #[test]
    fn german_and_english_words_break_between_their_syllables() {
        assert_eq!(marked("Physiotherapie"), "Phy|sio|the|ra|pie");
        assert_eq!(marked("Besprechung"), "Be|spre|chung");
        assert_eq!(marked("Fenster"), "Fens|ter");
        assert_eq!(marked("Zucker"), "Zu|cker");
        assert_eq!(marked("Handtuch"), "Hand|tuch");
        assert_eq!(marked("Übersicht"), "Über|sicht");
        assert_eq!(marked("meeting"), "mee|ting");
        assert_eq!(marked("Development"), "De|ve|lop|ment");
    }

    #[test]
    fn a_dash_or_a_slash_allows_a_break_without_an_added_hyphen() {
        let breaks = break_points("Stand-up/Retro");
        assert!(breaks.contains(&Break {
            at: 6,
            hyphen: false
        }));
        assert!(breaks.contains(&Break {
            at: 9,
            hyphen: false
        }));
    }

    #[test]
    fn short_parts_numbers_and_signs_get_no_syllable_break() {
        assert_eq!(marked("Abend"), "Abend");
        assert_eq!(marked("1234567"), "1234567");
        assert_eq!(marked("Oma"), "Oma");
        assert!(break_points("").is_empty());
    }
}
