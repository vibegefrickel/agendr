//! The display width of text, and the cuts and wraps that keep text inside its cells.

use super::hyphen::break_points;
use unicode_width::UnicodeWidthStr;

/// Measures a whole string like ratatui does. A sum over characters misses emoji sequences.
pub(in crate::ui) fn display_width(text: &str) -> usize {
    UnicodeWidthStr::width(text)
}

/// Gives the longest start of `text`, or its end if `from_end` is set, that is at most `limit`
/// columns wide. Each candidate is measured as a string, so that an emoji sequence keeps its width.
fn fitting_part(text: &str, limit: usize, from_end: bool) -> &str {
    let part = |boundary: usize| {
        if from_end {
            text.get(boundary..)
        } else {
            text.get(..boundary)
        }
        .unwrap_or_default()
    };
    let starts = text.char_indices().map(|(index, _)| index);
    let (mut fitting, candidates) = if from_end {
        (text.len(), starts.rev().collect::<Vec<_>>())
    } else {
        (0, starts.skip(1).chain([text.len()]).collect())
    };
    for boundary in candidates {
        if display_width(part(boundary)) > limit {
            break;
        }
        fitting = boundary;
    }
    part(fitting)
}

/// Cuts `text` to `max_width` columns and ends it with an ellipsis.
pub(in crate::ui) fn truncate_display_width(text: &str, max_width: usize) -> String {
    if display_width(text) <= max_width {
        return text.to_owned();
    }
    if max_width == 0 {
        return String::new();
    }
    if max_width == 1 {
        return "…".into();
    }
    // A trailing joiner binds the ellipsis to the emoji.
    let start = fitting_part(text, max_width - 1, false).trim_end_matches('\u{200d}');
    format!("{start}…")
}

/// Gives the part of an edited value that fits `width` columns. The edit happens at the end,
/// so a long value shows its last line and drops the start. A `↵` marks earlier lines.
pub(in crate::ui) fn tail_display_width(value: &str, width: u16) -> String {
    let line = value.rsplit('\n').next().unwrap_or_default();
    let marker = if line.len() < value.len() { "↵" } else { "" };
    let width = usize::from(width).saturating_sub(display_width(marker));
    if display_width(line) <= width {
        return format!("{marker}{line}");
    }
    if width == 0 {
        return marker.to_owned();
    }
    format!("{marker}…{}", fitting_part(line, width - 1, true))
}

/// Cuts a timeline label to `width` columns. A selection or bullet marker stays visible, because
/// a narrow Week column can be only a few cells wide.
pub(in crate::ui) fn fit_timeline_label(label: &str, width: u16) -> String {
    let width = usize::from(width);
    if width == 0 {
        return String::new();
    }
    for marker in ["▶ ", "• "] {
        if let Some(title) = label.strip_prefix(marker) {
            let marker_width = display_width(marker);
            if width <= marker_width {
                return marker.chars().next().unwrap_or(' ').to_string();
            }
            return format!(
                "{marker}{}",
                truncate_display_width(title, width - marker_width)
            );
        }
    }
    truncate_display_width(label, width)
}

/// Wraps a label into the rows of its box. When the text needs more rows, the last row holds
/// the rest with an ellipsis, so that no title is cut without a sign.
pub(in crate::ui) fn fit_label_lines(label: &str, width: u16, height: u16) -> Vec<String> {
    let width = usize::from(width);
    let height = usize::from(height);
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let mut lines = wrap_lines(label, width);
    if lines.len() > height {
        let rest = joined(&lines.split_off(height - 1));
        lines.push(WrappedLine {
            text: truncate_display_width(&rest, width),
            join: Join::Space,
        });
    }
    lines.into_iter().map(|line| line.text).collect()
}

/// Shortens a hint of " · " items to `width` columns. It drops the first items, because the
/// last items (such as "Esc close") are the most important. One item that is too wide truncates.
pub(in crate::ui) fn fit_hint(hint: &str, width: usize) -> String {
    if display_width(hint) <= width {
        return hint.to_owned();
    }
    let mut items = hint.trim().split(" · ").collect::<Vec<_>>();
    while items.len() > 1 {
        items.remove(0);
        let text = format!(" {} ", items.join(" · "));
        if display_width(&text) <= width {
            return text;
        }
    }
    truncate_display_width(&format!(" {} ", items.join(" · ")), width)
}

/// Breaks `text` at spaces into lines of at most `width` columns. A word wider than a line
/// fills the rest of the current line and goes on in the next lines. It breaks after a `-` or a
/// `/`, or between two syllables with an added `-`.
pub(in crate::ui) fn wrap_words(text: &str, width: usize) -> Vec<String> {
    wrap_lines(text, width)
        .into_iter()
        .map(|line| line.text)
        .collect()
}

/// How a wrapped line goes on in the next line of the source text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Join {
    /// A space between two words.
    Space,
    /// The same word, after a `-` or a `/` of the word.
    Word,
    /// The same word, after the `-` that the break added.
    Hyphen,
}

/// One line of a wrapped text and how it goes on in the next line.
#[derive(Debug)]
struct WrappedLine {
    text: String,
    join: Join,
}

/// Wraps `text` into lines of at most `width` columns, as `wrap_words` describes.
fn wrap_lines(text: &str, width: usize) -> Vec<WrappedLine> {
    let mut lines = Vec::new();
    if width == 0 {
        return lines;
    }
    let mut line = String::new();
    for word in text.split_whitespace() {
        let used = display_width(&line);
        if !line.is_empty() && display_width(word) <= width.saturating_sub(used + 1) {
            line.push(' ');
            line.push_str(word);
            continue;
        }
        if !line.is_empty() && display_width(word) <= width {
            lines.push(WrappedLine {
                text: std::mem::replace(&mut line, word.to_owned()),
                join: Join::Space,
            });
            continue;
        }
        place_long_word(word, width, &mut line, &mut lines);
    }
    if !line.is_empty() {
        lines.push(WrappedLine {
            text: line,
            join: Join::Space,
        });
    }
    lines
}

/// Puts a word that does not fit the current line: its head fills the line, and the rest goes
/// on in the next lines.
fn place_long_word(word: &str, width: usize, line: &mut String, lines: &mut Vec<WrappedLine>) {
    let mut rest = word;
    loop {
        let room = if line.is_empty() {
            width
        } else {
            width.saturating_sub(display_width(line) + 1)
        };
        if display_width(rest) <= room {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(rest);
            return;
        }
        match split_word(rest, room, line.is_empty()) {
            Some((head, tail, join)) => {
                if !line.is_empty() {
                    line.push(' ');
                }
                line.push_str(&head);
                lines.push(WrappedLine {
                    text: std::mem::take(line),
                    join,
                });
                rest = tail;
            }
            None => lines.push(WrappedLine {
                text: std::mem::take(line),
                join: Join::Space,
            }),
        }
    }
}

/// Splits a word into a head of at most `room` columns and the rest. It takes the last break
/// that fits. On an empty line without such a break, it cuts the word at the edge with a `-`.
fn split_word(word: &str, room: usize, empty_line: bool) -> Option<(String, &str, Join)> {
    let byte_index = |at: usize| {
        word.char_indices()
            .nth(at)
            .map_or(word.len(), |(index, _)| index)
    };
    let fitting = break_points(word).into_iter().rev().find_map(|point| {
        let head = word.get(..byte_index(point.at))?;
        let extra = usize::from(point.hyphen);
        (display_width(head) + extra <= room).then_some((point, head))
    });
    if let Some((point, head)) = fitting {
        let tail = word.get(head.len()..).unwrap_or_default();
        return Some(if point.hyphen {
            (format!("{head}-"), tail, Join::Hyphen)
        } else {
            (head.to_owned(), tail, Join::Word)
        });
    }
    if !empty_line {
        return None;
    }
    // A one-column line has no room for the `-`, so it takes one character.
    let head = fitting_part(word, room.saturating_sub(1).max(1), false);
    let head = if head.is_empty() {
        word.chars()
            .next()
            .map_or("", |first| word.get(..first.len_utf8()).unwrap_or_default())
    } else {
        head
    };
    let tail = word.get(head.len()..).unwrap_or_default();
    Some(if room >= 2 {
        (format!("{head}-"), tail, Join::Hyphen)
    } else {
        (head.to_owned(), tail, Join::Word)
    })
}

/// Joins wrapped lines back into their text: a space between two words, no space inside a word,
/// and no added `-`.
fn joined(lines: &[WrappedLine]) -> String {
    let mut text = String::new();
    for (index, line) in lines.iter().enumerate() {
        let last = index + 1 == lines.len();
        let part = match line.join {
            Join::Hyphen if !last => line.text.strip_suffix('-').unwrap_or(&line.text),
            _ => &line.text,
        };
        text.push_str(part);
        if line.join == Join::Space && !last {
            text.push(' ');
        }
    }
    text
}
