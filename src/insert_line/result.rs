//! The result types of the insert line and the rule that turns problems into a status.

use crate::model::{EventTimeInput, RecurrenceRule};

/// The event that an insert line describes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertLineDraft {
    /// The event title that the line gives.
    pub title: String,
    /// The start and the end that the line gives.
    pub time: EventTimeInput,
    /// If the calendar does not resolve, the ID is empty. The status is then not `Ready`.
    pub calendar_id: String,
    /// The place that the line gives. It is `None` when the line has no place.
    pub location: Option<String>,
    /// The notes that the line gives. It is `None` when the line has no notes.
    pub notes: Option<String>,
    /// The repeat rule that the line gives. It is empty when the line has no repeat.
    pub recurrence: Vec<RecurrenceRule>,
}

/// Tells if the draft is ready to save, or why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertLineStatus {
    /// The line is complete and the user can save it.
    Ready,
    /// The line misses a part, but more text can make it valid.
    Incomplete,
    /// The line has an error that more text does not fix.
    Invalid,
}

/// The parse result and the warnings that the preview shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertLineParseResult {
    /// The state of the line: ready, incomplete or invalid.
    pub status: InsertLineStatus,
    /// If the time resolves, the draft is present. An incomplete line and a line with an
    /// unknown calendar also have a draft, so that the preview and the full editor can show it.
    pub draft: Option<InsertLineDraft>,
    /// The errors come first, then the parts that are missing.
    pub warnings: Vec<String>,
}

/// One problem of a line. An incomplete line can become valid with more text.
#[derive(Debug)]
pub(super) enum Problem {
    Incomplete(String),
    Invalid(String),
}

/// Builds the result. An error makes the line invalid, a missing part makes it incomplete.
pub(super) fn result(
    draft: Option<InsertLineDraft>,
    problems: Vec<Problem>,
) -> InsertLineParseResult {
    let (mut warnings, mut missing) = (vec![], vec![]);
    for problem in problems {
        match problem {
            Problem::Invalid(warning) => warnings.push(warning),
            Problem::Incomplete(warning) => missing.push(warning),
        }
    }
    let status = if !warnings.is_empty() {
        InsertLineStatus::Invalid
    } else if !missing.is_empty() {
        InsertLineStatus::Incomplete
    } else {
        InsertLineStatus::Ready
    };
    warnings.append(&mut missing);
    InsertLineParseResult {
        status,
        draft,
        warnings,
    }
}
