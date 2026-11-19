//! The lexer of the insert line: it sorts the words of a line into the parts.

use super::{
    phrases::{TimeText, calendar_phrase, ends_location, starts_location, time_phrase},
    result::Problem,
};

/// The part of the line that a word goes into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Title,
    Location,
    Notes,
    Calendar,
}

/// The words of a part and the marker that started it. The warning of an empty part names the
/// marker.
#[derive(Debug, Default)]
pub(super) struct Marked<'a> {
    pub(super) marker: String,
    pub(super) words: Vec<&'a str>,
}

/// The words of a line, sorted into the parts. A part that is `None` has no marker.
#[derive(Debug, Default)]
pub(super) struct Parts<'a> {
    pub(super) time: Option<TimeText<'a>>,
    pub(super) title: Vec<&'a str>,
    pub(super) location: Option<Marked<'a>>,
    pub(super) notes: Option<Marked<'a>>,
    pub(super) calendar: Option<Marked<'a>>,
}

impl<'a> Parts<'a> {
    /// Gives the word list of `part`, so that the lexer needs no match per word.
    fn words(&mut self, part: Part) -> &mut Vec<&'a str> {
        let marked = match part {
            Part::Title => return &mut self.title,
            Part::Location => &mut self.location,
            Part::Notes => &mut self.notes,
            Part::Calendar => &mut self.calendar,
        };
        &mut marked.get_or_insert_default().words
    }

    /// Tells if a marker already started `part`. A later marker of that part stays text.
    fn started(&self, part: Part) -> bool {
        match part {
            Part::Title => true,
            Part::Location => self.location.is_some(),
            Part::Notes => self.notes.is_some(),
            Part::Calendar => self.calendar.is_some(),
        }
    }

    /// Starts `part` with the marker text, so that an empty part can name its marker.
    fn start(&mut self, part: Part, marker: String) {
        let marked = Some(Marked {
            marker,
            words: vec![],
        });
        match part {
            Part::Title => {}
            Part::Location => self.location = marked,
            Part::Notes => self.notes = marked,
            Part::Calendar => self.calendar = marked,
        }
    }
}

/// The punctuation that the lexer drops after a closing parenthesis, so that
/// `(Kuchen), im Cafe` adds no comma to the title.
const CLOSING_PUNCTUATION: [char; 6] = [',', '.', ';', ':', '!', '?'];

/// The state of the lexer: the parts, the part of the next word and the open parentheses.
struct Lexer<'a> {
    parts: Parts<'a>,
    current: Part,
    /// The parentheses of the notes that are open. Inside them, every word is text.
    depth: usize,
}

/// Sorts the words into the parts. A phrase or a marker starts its part, and the part runs to
/// the next phrase, marker or parenthesis. The `/` notes run to the end of the line, because
/// notes are free text. A phrase of a part that already started stays text.
pub(super) fn split(input: &str) -> Parts<'_> {
    let words = input.split_whitespace().collect::<Vec<_>>();
    let mut lexer = Lexer {
        parts: Parts::default(),
        current: Part::Title,
        depth: 0,
    };
    let mut index = 0;
    while let Some(rest) = words.get(index..)
        && !rest.is_empty()
    {
        index += lexer.step(rest, index == 0);
    }
    lexer.parts
}

impl<'a> Lexer<'a> {
    /// Sorts the words at the start of `words` and gives the number of words that it takes.
    fn step(&mut self, words: &[&'a str], first: bool) -> usize {
        let Some(&word) = words.first() else {
            return 1;
        };
        if self.depth > 0 {
            self.parenthesis_word(word, false);
            return 1;
        }
        if self.current == Part::Notes {
            self.text(&[word]);
            return 1;
        }
        if let Some((time, taken)) = time_phrase(words, first) {
            if self.parts.time.is_none() {
                self.parts.time = Some(time);
                self.current = Part::Title;
            } else {
                self.text(words.get(..taken).unwrap_or_default());
            }
            return taken;
        }
        if let Some(taken) = calendar_phrase(words) {
            return self.phrase(Part::Calendar, words.get(..taken).unwrap_or_default());
        }
        // A location word at the end of the line is text, so `Check in` stays a title.
        if starts_location(word) && words.len() > 1 {
            return self.phrase(Part::Location, &[word]);
        }
        if let Some(rest) = word.strip_prefix('@') {
            return self.symbol(Part::Location, word, rest);
        }
        if let Some(rest) = word.strip_prefix('/') {
            return self.symbol(Part::Notes, word, rest);
        }
        if word.starts_with('(') && !self.parts.started(Part::Notes) {
            self.parts.start(Part::Notes, "(".into());
            self.parenthesis_word(word, true);
            return 1;
        }
        if self.current == Part::Location && ends_location(word) {
            self.current = Part::Title;
        }
        self.text(&[word]);
        1
    }

    /// Adds words to the current part as text.
    fn text(&mut self, words: &[&'a str]) {
        self.parts.words(self.current).extend_from_slice(words);
    }

    /// Starts `part` with a word phrase, or keeps the phrase as text if the part started.
    fn phrase(&mut self, part: Part, phrase: &[&'a str]) -> usize {
        if self.parts.started(part) {
            self.text(phrase);
        } else {
            self.parts.start(part, phrase.join(" "));
            self.current = part;
        }
        phrase.len()
    }

    /// Starts `part` with a symbol at the start of `word`, so `@Cafe` gives the location "Cafe".
    fn symbol(&mut self, part: Part, word: &'a str, rest: &'a str) -> usize {
        if self.parts.started(part) {
            self.text(&[word]);
            return 1;
        }
        let symbol = word.chars().take(1).collect();
        self.parts.start(part, symbol);
        self.current = part;
        self.push_text(rest);
        1
    }

    /// Adds a word inside the parentheses of the notes. The parenthesis that closes the last
    /// open one ends the notes. The lexer drops the punctuation right after it. The rest of the
    /// word and the next words go to the title, so `(a)b` keeps the "b".
    fn parenthesis_word(&mut self, word: &'a str, opening: bool) {
        let text = if opening {
            word.strip_prefix('(').unwrap_or(word)
        } else {
            word
        };
        let mut depth = self.depth + usize::from(opening);
        let close = text.char_indices().find_map(|(index, character)| {
            match character {
                '(' => depth += 1,
                ')' => depth = depth.saturating_sub(1),
                _ => {}
            }
            (character == ')' && depth == 0).then_some(index)
        });
        self.current = Part::Notes;
        let Some((inside, after)) = close.and_then(|index| text.split_at_checked(index)) else {
            self.depth = depth;
            self.push_text(text);
            return;
        };
        self.push_text(inside);
        self.depth = 0;
        self.current = Part::Title;
        let after = after.strip_prefix(')').unwrap_or(after);
        self.push_text(after.trim_start_matches(CLOSING_PUNCTUATION));
    }

    /// Adds one piece of a word to the current part. An empty piece adds no word.
    fn push_text(&mut self, text: &'a str) {
        if !text.is_empty() {
            self.text(&[text]);
        }
    }
}

/// Joins the words of an optional part. A marker without text is an incomplete line, and the
/// warning comes from `missing` with the marker text.
pub(super) fn part_text(
    part: Option<Marked<'_>>,
    missing: fn(&str) -> String,
    problems: &mut Vec<Problem>,
) -> Option<String> {
    let part = part?;
    let text = part.words.join(" ");
    if text.is_empty() {
        problems.push(Problem::Incomplete(missing(&part.marker)));
        return None;
    }
    Some(text)
}
