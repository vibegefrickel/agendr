//! The search query, the ranking of the search results and the date jump.

use crate::{
    app::{App, ClockZone, Modal},
    model::Event,
};
use chrono::{Datelike, Duration, NaiveDate};

impl App {
    /// Gives the results for the query of the open search, or no results without a search.
    pub fn search_results(&self) -> Vec<&Event> {
        match self.modal() {
            Some(Modal::Search(search)) => self.search_results_for(&search.query),
            _ => vec![],
        }
    }

    /// Gives the ranked events that match `query`, so that a test can search without a modal.
    pub fn search_results_for(&self, query: &str) -> Vec<&Event> {
        let query = SearchQuery::parse(query);
        if query.is_empty() {
            return vec![];
        }
        let zone = self.clock.zone();
        let mut events = self
            .snapshot
            .events
            .iter()
            .filter(|event| {
                query
                    .calendar
                    .as_ref()
                    .is_none_or(|filter| self.event_in_calendar(event, filter))
                    && query.location.as_ref().is_none_or(|filter| {
                        normalized_search_text(&event.location).contains(filter)
                    })
                    && query
                        .recurring
                        .is_none_or(|value| event.has_recurrence == value)
                    && query.all_day.is_none_or(|value| event.all_day == value)
                    && event_matches_search_dates(
                        event,
                        query.from,
                        query.to,
                        event.display_start_date_in(&zone),
                    )
                    && query.attendee.as_ref().is_none_or(|filter| {
                        let attendee_text = normalized_search_text(
                            &event
                                .attendees
                                .iter()
                                .map(|attendee| format!("{} {}", attendee.name, attendee.email))
                                .collect::<Vec<_>>()
                                .join(" "),
                        );
                        attendee_text.contains(filter)
                    })
                    && (query.terms.is_empty() || {
                        let calendar = self
                            .snapshot
                            .calendars
                            .iter()
                            .find(|calendar| calendar.id == event.calendar_id);
                        let text = event.searchable_text(calendar);
                        query.terms.iter().all(|word| text.contains(word))
                    })
            })
            .collect::<Vec<_>>();
        events.sort_by_key(|event| search_rank(event, &query, self.active_date, zone));
        events
    }

    /// Matches the normalized `/calendar:` value with the calendar ID or the calendar title.
    /// `EventKit` IDs are uppercase UUIDs, and the query is lowercase.
    fn event_in_calendar(&self, event: &Event, filter: &str) -> bool {
        normalized_search_text(&event.calendar_id) == filter
            || self
                .calendar(&event.calendar_id)
                .is_some_and(|calendar| normalized_search_text(&calendar.title) == filter)
    }
}

/// Takes `today` from the caller, so that `App::clock` fixes the relative dates and the year.
pub fn parse_date_jump_on(input: &str, today: NaiveDate) -> Option<NaiveDate> {
    let value = input.trim();
    match value.to_ascii_lowercase().as_str() {
        "today" => Some(today),
        "tomorrow" => Some(today + Duration::days(1)),
        "yesterday" => Some(today - Duration::days(1)),
        _ => NaiveDate::parse_from_str(value, "%Y-%m-%d")
            .ok()
            .or_else(|| NaiveDate::parse_from_str(value, "%d.%m.%Y").ok())
            .or_else(|| {
                NaiveDate::parse_from_str(&format!("{value} {}", today.year()), "%b %d %Y").ok()
            }),
    }
}

/// A parsed search: the free terms and the `/name:value` filters.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    pub terms: Vec<String>,
    /// A calendar ID or a calendar title, in normalized lowercase text.
    pub calendar: Option<String>,
    pub location: Option<String>,
    pub attendee: Option<String>,
    pub recurring: Option<bool>,
    pub all_day: Option<bool>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
}

impl SearchQuery {
    /// Splits the input into terms and filters. A filter without a valid value has no effect,
    /// and an unknown filter is no term.
    pub fn parse(input: &str) -> Self {
        let mut query = Self::default();
        for token in search_tokens(input) {
            let lower = normalized_search_text(&token);
            if let Some(value) = lower.strip_prefix("/calendar:") {
                if !value.is_empty() {
                    query.calendar = Some(value.into());
                }
            } else if let Some(value) = lower.strip_prefix("/location:") {
                if !value.is_empty() {
                    query.location = Some(value.into());
                }
            } else if let Some(value) = lower.strip_prefix("/attendee:") {
                if !value.is_empty() {
                    query.attendee = Some(value.into());
                }
            } else if let Some(value) = lower.strip_prefix("/recurring:") {
                query.recurring = parse_search_bool(value);
            } else if let Some(value) = lower.strip_prefix("/all-day:") {
                query.all_day = parse_search_bool(value);
            } else if let Some(value) = token.strip_prefix("/from:") {
                query.from = NaiveDate::parse_from_str(value, "%Y-%m-%d").ok();
            } else if let Some(value) = token.strip_prefix("/to:") {
                query.to = NaiveDate::parse_from_str(value, "%Y-%m-%d").ok();
            } else if !token.starts_with('/') {
                query.terms.push(lower);
            }
        }
        query
    }

    fn is_empty(&self) -> bool {
        self.terms.is_empty()
            && self.calendar.is_none()
            && self.location.is_none()
            && self.attendee.is_none()
            && self.recurring.is_none()
            && self.all_day.is_none()
            && self.from.is_none()
            && self.to.is_none()
    }
}

fn parse_search_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn normalized_search_text(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn search_rank(
    event: &Event,
    query: &SearchQuery,
    active_date: NaiveDate,
    zone: ClockZone,
) -> (u8, i64, NaiveDate, String) {
    let start_date = event.display_start_date_in(&zone);
    let text = query.terms.join(" ");
    let title = normalized_search_text(&event.title);
    let field_rank = if text.is_empty() {
        4
    } else if title == text {
        0
    } else if title.starts_with(&text) {
        1
    } else if title.contains(&text) {
        2
    } else {
        3
    };
    (
        field_rank,
        (start_date - active_date).num_days().abs(),
        start_date,
        event.id.clone(),
    )
}

fn search_tokens(input: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for character in input.chars() {
        match character {
            '"' => quoted = !quoted,
            character if character.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    tokens.push(std::mem::take(&mut current));
                }
            }
            _ => current.push(character),
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

/// Matches the date filters. A timed or a legacy all-day event matches by its start date. A
/// trusted all-day event matches each date that it covers, without a time zone.
fn event_matches_search_dates(
    event: &Event,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    legacy_start_date: NaiveDate,
) -> bool {
    if let Some((start, end_exclusive)) = event.all_day_date_range() {
        return match (from, to) {
            (Some(from), Some(to)) => {
                let query_end_exclusive = to.checked_add_signed(Duration::days(1)).unwrap_or(to);
                start < query_end_exclusive && end_exclusive > from
            }
            (Some(from), None) => end_exclusive > from,
            (None, Some(to)) => start <= to,
            (None, None) => true,
        };
    }
    from.is_none_or(|date| legacy_start_date >= date)
        && to.is_none_or(|date| legacy_start_date <= date)
}

#[cfg(test)]
mod tests;
