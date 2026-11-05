//! The insert line parser. One line of text describes a new event on the active date. The line
//! never parses a date, and the caller gives all context, so the result never depends on the
//! machine clock or `EventKit`.

use crate::{
    app::ClockZone,
    config::EventConfig,
    model::{CalendarInfo, EventTimeInput},
};
use chrono::NaiveDate;

/// The app state that the parser reads.
#[derive(Debug, Clone, Copy)]
pub struct InsertLineContext<'a> {
    /// The active date. The new event goes on this date.
    pub date: NaiveDate,
    /// The zone of the app clock. Times parse in this zone.
    pub zone: ClockZone,
    pub event: &'a EventConfig,
    pub calendars: &'a [CalendarInfo],
}

/// The event that an insert line describes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InsertLineDraft {
    pub title: String,
    pub time: EventTimeInput,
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
    pub draft: Option<InsertLineDraft>,
    pub warnings: Vec<String>,
}

/// Parses an insert line. The grammar comes in phase 2, so every line is incomplete for now.
pub fn parse(_input: &str, _context: InsertLineContext<'_>) -> InsertLineParseResult {
    InsertLineParseResult {
        status: InsertLineStatus::Incomplete,
        draft: None,
        warnings: vec!["The insert line comes in phase 2".to_owned()],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn every_line_is_incomplete_until_the_grammar_arrives() {
        let config = Config::default();
        let result = parse(
            "14:00 Stand-up",
            InsertLineContext {
                date: NaiveDate::from_ymd_opt(2026, 11, 5).unwrap(),
                zone: ClockZone::Machine,
                event: &config.event,
                calendars: &[],
            },
        );
        assert_eq!(result.status, InsertLineStatus::Incomplete);
        assert_eq!(result.draft, None);
        assert_eq!(result.warnings, ["The insert line comes in phase 2"]);
    }
}
