//! The display width of text, and the cuts and wraps that keep text inside its cells.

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
    let mut lines = wrap_words(label, width);
    if lines.len() > height {
        let rest = lines.split_off(height - 1).join(" ");
        lines.push(truncate_display_width(&rest, width));
    }
    lines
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

/// Breaks `text` at spaces into lines of at most `width` columns. A longer word is truncated.
pub(in crate::ui) fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    for word in text.split_whitespace() {
        let word = truncate_display_width(word, width);
        if line.is_empty() {
            line = word;
        } else if display_width(&line) + 1 + display_width(&word) <= width {
            line.push(' ');
            line.push_str(&word);
        } else {
            lines.push(std::mem::replace(&mut line, word));
        }
    }
    if !line.is_empty() {
        lines.push(line);
    }
    lines
}
