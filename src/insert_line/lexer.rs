//! The lexer of the insert line: it sorts the words of a line into the parts.

use super::{result::Problem, time::time_range};

/// The part of the line that a word goes into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Title,
    Location,
    Notes,
    Calendar,
}

/// The words of a line, sorted into the parts. A part that is `None` has no marker.
#[derive(Debug, Default)]
pub(super) struct Parts<'a> {
    pub(super) time: Option<&'a str>,
    pub(super) title: Vec<&'a str>,
    pub(super) location: Option<Vec<&'a str>>,
    pub(super) notes: Option<Vec<&'a str>>,
    pub(super) calendar: Option<Vec<&'a str>>,
}

impl<'a> Parts<'a> {
    /// Gives the word list of `part`, so that the split needs no match per word.
    fn words(&mut self, part: Part) -> &mut Vec<&'a str> {
        match part {
            Part::Title => &mut self.title,
            Part::Location => self.location.get_or_insert_default(),
            Part::Notes => self.notes.get_or_insert_default(),
            Part::Calendar => self.calendar.get_or_insert_default(),
        }
    }

    /// Tells if a marker already started `part`.
    fn started(&self, part: Part) -> bool {
        match part {
            Part::Title => true,
            Part::Location => self.location.is_some(),
            Part::Notes => self.notes.is_some(),
            Part::Calendar => self.calendar.is_some(),
        }
    }
}

/// Sorts the words into the parts. Only the first word can be the time. A marker that starts
/// a word also starts its part, so `@Cafe` gives the location "Cafe". A marker of a part that
/// already started stays text, so the notes can hold a `/`.
pub(super) fn split(input: &str) -> Parts<'_> {
    let mut parts = Parts::default();
    let mut current = Part::Title;
    for (index, word) in input.split_whitespace().enumerate() {
        if index == 0 && time_range(word).is_some() {
            parts.time = Some(word);
            continue;
        }
        let marker = if word == "IN" {
            Some((Part::Calendar, ""))
        } else if let Some(rest) = word.strip_prefix('@') {
            Some((Part::Location, rest))
        } else {
            word.strip_prefix('/').map(|rest| (Part::Notes, rest))
        };
        match marker {
            Some((part, rest)) if !parts.started(part) => {
                current = part;
                let words = parts.words(part);
                if !rest.is_empty() {
                    words.push(rest);
                }
            }
            _ => parts.words(current).push(word),
        }
    }
    parts
}

/// Joins the words of an optional part. A marker without text is an incomplete line.
pub(super) fn part_text(
    words: Option<Vec<&str>>,
    missing: &str,
    problems: &mut Vec<Problem>,
) -> Option<String> {
    let text = words?.join(" ");
    if text.is_empty() {
        problems.push(Problem::Incomplete(missing.into()));
        return None;
    }
    Some(text)
}
