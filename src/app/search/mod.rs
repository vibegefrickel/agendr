//! The search query, the ranking of the search results and the date jump.

use crate::{
    app::{App, Modal, QueryList},
    layout::{FIRST_YEAR, LAST_YEAR},
    model::Event,
};
use jiff::{ToSpan as _, civil::Date, tz::TimeZone};

impl App {
    /// Gives the results for the query of the open search, or no results without a search.
    pub fn search_results(&self) -> Vec<&Event> {
        match self.modal() {
            Some(Modal::Search(search)) => self.resolve_search_results(search),
            _ => vec![],
        }
    }

    /// Resolves the stored result indices to events. An index without an event is skipped.
    pub(crate) fn resolve_search_results(&self, search: &QueryList) -> Vec<&Event> {
        search
            .result_indices
            .iter()
            .filter_map(|index| self.snapshot.events.get(*index))
            .collect()
    }

    /// Computes the result list of each search in the modal stack again. Call it after the
    /// query, the events or the active date change, so that a draw never filters or sorts.
    /// A search below another overlay refreshes too, because it shows its list again later.
    /// The selected row stays inside the new list, so that `Enter` always finds a result.
    /// A query edit uses this, because it selects the first row on purpose.
    pub(crate) fn refresh_search_results(&mut self) {
        self.refresh_search_results_keeping(vec![]);
    }

    /// Gives the id of the selected result of each modal in the stack, `None` for other modals.
    /// Call it before a snapshot swap, because the stored indices point into the old snapshot.
    pub(crate) fn selected_search_event_ids(&self) -> Vec<Option<String>> {
        self.modal_stack
            .iter()
            .map(|modal| match modal {
                Modal::Search(search) => search
                    .result_indices
                    .get(search.selected)
                    .and_then(|index| self.snapshot.events.get(*index))
                    .map(|event| event.id.clone()),
                _ => None,
            })
            .collect()
    }

    /// Refreshes the results and moves each selected row to the event in `selected_ids`. A missing
    /// id or an id that is gone leaves the clamp.
    pub(crate) fn refresh_search_results_keeping(&mut self, selected_ids: Vec<Option<String>>) {
        let refreshed = self
            .modal_stack
            .iter()
            .map(|modal| match modal {
                Modal::Search(search) => Some(self.search_result_indices_for(search.query.text())),
                _ => None,
            })
            .collect::<Vec<_>>();
        let events = &self.snapshot.events;
        for ((modal, indices), selected_id) in self
            .modal_stack
            .iter_mut()
            .zip(refreshed)
            .zip(selected_ids.into_iter().chain(std::iter::repeat(None)))
        {
            if let (Modal::Search(search), Some(indices)) = (modal, indices) {
                let kept = selected_id
                    .and_then(|id| indices.iter().position(|index| events[*index].id == id));
                search.selected =
                    kept.unwrap_or_else(|| search.selected.min(indices.len().saturating_sub(1)));
                search.result_indices = indices;
            }
        }
    }

    /// Gives the ranked events that match `query`, so that a test can search without a modal.
    pub fn search_results_for(&self, query: &str) -> Vec<&Event> {
        self.search_result_indices_for(query)
            .into_iter()
            .map(|index| &self.snapshot.events[index])
            .collect()
    }

    /// Filters and ranks the events for `query` and gives their indices in the snapshot.
    fn search_result_indices_for(&self, query: &str) -> Vec<usize> {
        let query = SearchQuery::parse(query);
        if query.is_empty() {
            return vec![];
        }
        let zone = self.clock.zone();
        let events = &self.snapshot.events;
        let mut indices = (0..events.len())
            .filter(|index| self.matches_search_query(&events[*index], &query, &zone))
            .collect::<Vec<_>>();
        indices.sort_by_cached_key(|index| {
            search_rank(&events[*index], &query, self.active_date, &zone)
        });
        indices
    }

    /// Tells whether `event` passes every filter and holds every word of `query`.
    fn matches_search_query(&self, event: &Event, query: &SearchQuery, zone: &TimeZone) -> bool {
        query
            .calendar
            .as_ref()
            .is_none_or(|filter| self.event_in_calendar(event, filter))
            && query
                .location
                .as_ref()
                .is_none_or(|filter| normalized_search_text(&event.location).contains(filter))
            && query
                .recurring
                .is_none_or(|value| event.has_recurrence == value)
            && query.all_day.is_none_or(|value| event.all_day == value)
            && event_matches_search_dates(
                event,
                query.from,
                query.to,
                event.display_start_date_in(zone),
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
/// A year outside the Years view gives `None`, because the range math of a date near the
/// limit of `jiff` panics.
pub fn parse_date_jump_on(input: &str, today: Date) -> Option<Date> {
    let value = input.trim();
    let parsed = match value.to_ascii_lowercase().as_str() {
        "today" => Some(today),
        "tomorrow" => Some(today + 1.day()),
        "yesterday" => Some(today - 1.day()),
        _ => Date::strptime("%Y-%m-%d", value)
            .ok()
            .or_else(|| Date::strptime("%d.%m.%Y", value).ok())
            .or_else(|| Date::strptime("%b %d %Y", format!("{value} {}", today.year())).ok()),
    };
    parsed.filter(|date| (FIRST_YEAR..=LAST_YEAR).contains(&i32::from(date.year())))
}

/// A parsed search: the free terms and the `/name:value` filters.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct SearchQuery {
    /// The free words. Each word must appear in the event text.
    pub terms: Vec<String>,
    /// A calendar ID or a calendar title, in normalized lowercase text.
    pub calendar: Option<String>,
    /// The `/location:` filter in normalized lowercase text.
    pub location: Option<String>,
    /// The `/attendee:` filter in normalized lowercase text.
    pub attendee: Option<String>,
    /// The `/recurring:` filter. `Some(true)` keeps only events with a recurrence.
    pub recurring: Option<bool>,
    /// The `/all-day:` filter. `Some(true)` keeps only all-day events.
    pub all_day: Option<bool>,
    /// The `/from:` filter. The first date that an event can touch.
    pub from: Option<Date>,
    /// The `/to:` filter. The last date that an event can touch.
    pub to: Option<Date>,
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
                query.from = Date::strptime("%Y-%m-%d", value).ok();
            } else if let Some(value) = token.strip_prefix("/to:") {
                query.to = Date::strptime("%Y-%m-%d", value).ok();
            } else if !token.starts_with('/') {
                query.terms.push(lower);
            }
        }
        query
    }

    /// Tells whether the query has no word and no filter. An empty query shows no results.
    const fn is_empty(&self) -> bool {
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

/// Reads the value of a `true` or `false` filter. Another value gives no filter.
fn parse_search_bool(value: &str) -> Option<bool> {
    match value {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// Lowercases the text and joins its words with single spaces. The space and the case of a
/// match then do not count.
fn normalized_search_text(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Gives the sort key of a result. The key holds the closeness of the title match, the
/// distance from the active date, the date and the identity.
fn search_rank(
    event: &Event,
    query: &SearchQuery,
    active_date: Date,
    zone: &TimeZone,
) -> (u8, i64, Date, String) {
    let start_date = event.display_start_date_in(zone);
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
        i64::from((start_date - active_date).get_days()).abs(),
        start_date,
        event.id.clone(),
    )
}

/// Splits the query at the white space outside double quotes and drops the quotes.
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
    from: Option<Date>,
    to: Option<Date>,
    legacy_start_date: Date,
) -> bool {
    if let Some((start, end_exclusive)) = event.all_day_date_range() {
        return match (from, to) {
            (Some(from), Some(to)) => {
                let query_end_exclusive = to.checked_add(1.day()).ok().unwrap_or(to);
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
