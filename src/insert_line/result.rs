//! The result types of the insert line and the rule that turns problems into a status.

use crate::model::EventTimeInput;

/// The event that an insert line describes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertLineDraft {
    pub title: String,
    pub time: EventTimeInput,
    /// The ID is empty when the calendar does not resolve. The status is then not `Ready`.
    pub calendar_id: String,
    pub location: Option<String>,
    pub notes: Option<String>,
}

/// Tells if the draft is ready to save, or why not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InsertLineStatus {
    Ready,
    Incomplete,
    Invalid,
}

/// The parse result and the warnings that the preview shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertLineParseResult {
    pub status: InsertLineStatus,
    /// The draft is present when the time resolves. An incomplete line and a line with an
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
