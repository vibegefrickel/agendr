//! The calendar match of the insert line: the name after `im Kalender`, `in Kalender` or
//! `in calendar` to a calendar ID.

use super::{lexer::Marked, result::Problem};
use crate::model::CalendarInfo;

/// Finds the calendar of the line. Without a name, the default calendar wins, or else the first
/// calendar that takes new events. A name matches as a substring without case, and an exact title
/// wins over a substring.
pub(super) fn calendar_id(
    name: Option<&Marked<'_>>,
    calendars: &[CalendarInfo],
    default_id: Option<&str>,
) -> Result<String, Problem> {
    let writable = || {
        calendars
            .iter()
            .filter(|calendar| calendar.permissions.can_create_events)
    };
    let Some(name) = name else {
        return writable()
            .find(|calendar| Some(calendar.id.as_str()) == default_id)
            .or_else(|| writable().next())
            .map(|calendar| calendar.id.clone())
            .ok_or_else(|| Problem::Invalid("No calendar takes new events".into()));
    };
    let marker = &name.marker;
    let name = name.words.join(" ");
    if name.is_empty() {
        return Err(Problem::Incomplete(format!(
            "Add a calendar name after “{marker}”"
        )));
    }
    let needle = name.to_lowercase();
    let matches = |calendar: &&CalendarInfo| calendar.title.to_lowercase().contains(&needle);
    let found = writable().filter(matches).collect::<Vec<_>>();
    let exact = found
        .iter()
        .copied()
        .filter(|calendar| calendar.title.to_lowercase() == needle)
        .collect::<Vec<_>>();
    let candidates = if exact.is_empty() { found } else { exact };
    match candidates.as_slice() {
        [calendar] => Ok(calendar.id.clone()),
        [] if calendars.iter().any(|calendar| matches(&calendar)) => {
            Err(Problem::Invalid(format!("Calendar “{name}” is read-only")))
        }
        [] => Err(Problem::Invalid(format!("Calendar “{name}” was not found"))),
        several => Err(Problem::Invalid(format!(
            "Calendar “{name}” is ambiguous: {}",
            calendar_names(several)
        ))),
    }
}

/// Lists the titles of the matching calendars. A title that occurs more than once gets its
/// account, so that the user sees which calendars match.
fn calendar_names(calendars: &[&CalendarInfo]) -> String {
    calendars
        .iter()
        .map(|calendar| {
            let repeated = calendars
                .iter()
                .filter(|other| other.title == calendar.title)
                .count()
                > 1;
            if repeated && !calendar.account.is_empty() {
                format!("{} ({})", calendar.title, calendar.account)
            } else {
                calendar.title.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}
