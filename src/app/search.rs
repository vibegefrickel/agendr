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

/// Date filters retain their legacy start-date behavior for timed and old
/// all-day payloads. Trusted all-day metadata instead matches the event's
/// calendar-date coverage, without deriving a date through a time zone.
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
mod tests {
    use super::*;
    use crate::{
        app::{Clock, View, keys::UserAction, test_support::open_search},
        backend::CalendarBackend,
        config::Config,
        model::Snapshot,
    };
    use chrono::{TimeZone, Utc};
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    #[test]
    fn a_date_jump_reads_today_from_the_app_clock() {
        let end_of_year = chrono_tz::Europe::Berlin
            .with_ymd_and_hms(2026, 12, 31, 23, 30, 0)
            .unwrap();
        let app = App::with_clock(
            Config::default(),
            Snapshot::default(),
            Clock::Fixed(end_of_year),
        );
        let today = app.clock.today();
        let date = |year, month, day| NaiveDate::from_ymd_opt(year, month, day);
        assert_eq!(parse_date_jump_on(" Today ", today), date(2026, 12, 31));
        assert_eq!(parse_date_jump_on("tomorrow", today), date(2027, 1, 1));
        assert_eq!(parse_date_jump_on("yesterday", today), date(2026, 12, 30));
        assert_eq!(parse_date_jump_on("Mar 5", today), date(2026, 3, 5));
        assert_eq!(parse_date_jump_on("05.03.2025", today), date(2025, 3, 5));
        assert_eq!(parse_date_jump_on("2024-02-29", today), date(2024, 2, 29));
        assert_eq!(parse_date_jump_on("next week", today), None);
    }

    #[tokio::test]
    async fn trusted_all_day_search_and_defaults_never_use_compatibility_start() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let event: Event = serde_json::from_value(serde_json::json!({
            "id": "trusted-search-event",
            "calendarId": "personal",
            "title": "Timezone-safe holiday",
            "start": "2026-09-09T00:00:00Z",
            "end": "2026-09-10T00:00:00Z",
            "allDay": true,
            "allDayStartDate": "2026-09-10",
            "allDayEndDateExclusive": "2026-09-11",
        }))
        .unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events: vec![event],
                ..Snapshot::default()
            },
        );
        open_search(&mut app, "holiday");
        app.handle_search(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
        assert_eq!(
            app.active_date,
            NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
            "search navigation must use the trusted floating start date"
        );
        assert_eq!(
            app.selected_event_ref().map(|event| event.id.as_str()),
            Some("trusted-search-event")
        );
        let _ = app.execute_action(UserAction::ChangeView(View::Month));
        assert_eq!(
            app.selected_event_ref().map(|event| event.id.as_str()),
            Some("trusted-search-event"),
            "search activation must retain the same occurrence across a view switch"
        );

        app.view = View::Day;
        app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        assert_eq!(app.suggested_start_minute(), 9 * 60);
    }

    #[test]
    fn parses_deterministic_search_filters_with_quotes() {
        let query = SearchQuery::parse(
            "/calendar:calendar-work /attendee:\"Ada Lovelace\" /recurring:true /all-day:false /from:2026-09-01 /to:2026-09-30 /location:Munich migration",
        );
        assert_eq!(query.calendar.as_deref(), Some("calendar-work"));
        assert_eq!(query.location.as_deref(), Some("munich"));
        assert_eq!(query.attendee.as_deref(), Some("ada lovelace"));
        assert_eq!(query.recurring, Some(true));
        assert_eq!(query.all_day, Some(false));
        assert_eq!(query.from.unwrap().to_string(), "2026-09-01");
        assert_eq!(query.to.unwrap().to_string(), "2026-09-30");
        assert_eq!(query.terms, ["migration"]);
    }

    #[tokio::test]
    async fn offline_search_filters_and_ranks_cached_events_deterministically() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let event = |id: &str,
                     calendar_id: &str,
                     title: &str,
                     start: &str,
                     notes: &str,
                     location: &str,
                     all_day: bool,
                     recurring: bool| {
            let mut value = serde_json::json!({
                "id": id, "calendarId": calendar_id, "title": title,
                "start": start, "end": "2026-09-10T11:00:00Z",
                "allDay": all_day, "notes": notes, "location": location,
                "hasRecurrence": recurring,
                "attendees": [{"name": "Ada Lovelace", "email": "ada@example.test"}],
            });
            if all_day {
                value["allDayStartDate"] = serde_json::json!("2026-09-10");
                value["allDayEndDateExclusive"] = serde_json::json!("2026-09-13");
            }
            serde_json::from_value::<Event>(value).unwrap()
        };
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                events: vec![
                    event(
                        "contains",
                        "work",
                        "Planning notes",
                        "2026-09-10T12:00:00Z",
                        "Unicode CAFÉ",
                        "München",
                        false,
                        false,
                    ),
                    event(
                        "exact",
                        "work",
                        "Planning",
                        "2026-09-10T09:00:00Z",
                        "",
                        "Berlin",
                        false,
                        true,
                    ),
                    event(
                        "all-day",
                        "personal",
                        "Holiday",
                        "2026-09-09T00:00:00Z",
                        "",
                        "",
                        true,
                        true,
                    ),
                ],
                ..Snapshot::default()
            },
        );
        app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();

        open_search(&mut app, "planning");
        assert_eq!(
            app.search_results()
                .iter()
                .map(|event| event.id.as_str())
                .collect::<Vec<_>>(),
            ["exact", "contains"]
        );
        open_search(&mut app, "café");
        assert_eq!(app.search_results()[0].id, "contains");
        open_search(&mut app, "münchen");
        assert_eq!(app.search_results()[0].id, "contains");
        open_search(&mut app, "/attendee:ada");
        assert_eq!(app.search_results().len(), 3);
        open_search(&mut app, "/calendar:work /recurring:true");
        assert_eq!(app.search_results()[0].id, "exact");
        open_search(&mut app, "/all-day:true /from:2026-09-12 /to:2026-09-12");
        assert_eq!(app.search_results()[0].id, "all-day");
        open_search(&mut app, "/all-day:false /from:2026-09-10 /to:2026-09-10");
        assert_eq!(app.search_results().len(), 2);
        open_search(&mut app, "");
        assert!(app.search_results().is_empty());
        open_search(&mut app, "missing");
        assert!(app.search_results().is_empty());
    }

    #[test]
    fn trusted_all_day_search_filters_use_date_coverage_not_legacy_start() {
        let event: Event = serde_json::from_value(serde_json::json!({
            "id": "all-day-search",
            "calendarId": "personal",
            "title": "Trip",
            "start": "2026-09-09T22:00:00Z",
            "end": "2026-09-12T22:00:00Z",
            "allDay": true,
            "allDayStartDate": "2026-09-10",
            "allDayEndDateExclusive": "2026-09-13",
            "hasRecurrence": true,
            "recurrence": [{"frequency": "weekly", "interval": 1}],
        }))
        .unwrap();
        let date = |day| NaiveDate::from_ymd_opt(2026, 9, day).unwrap();
        assert!(event_matches_search_dates(
            &event,
            Some(date(10)),
            Some(date(12)),
            event.display_start_date_in(&Utc),
        ));
        assert!(event_matches_search_dates(
            &event,
            Some(date(12)),
            Some(date(12)),
            event.display_start_date_in(&Utc),
        ));
        assert!(!event_matches_search_dates(
            &event,
            Some(date(13)),
            Some(date(13)),
            event.display_start_date_in(&Utc),
        ));
        assert!(event.has_recurrence);
    }

    #[tokio::test]
    async fn the_calendar_filter_matches_an_uppercase_id_and_the_calendar_title() {
        let backend = crate::backend::MockBackend::seeded();
        let mut calendar = backend.calendars().await.unwrap().remove(0);
        calendar.id = "8F3A2C1E-UPPER-CASE".into();
        calendar.title = "Team Work".into();
        let event: Event = serde_json::from_value(serde_json::json!({
            "id": "filtered",
            "calendarId": "8F3A2C1E-UPPER-CASE",
            "title": "Planning",
            "start": "2026-09-10T09:00:00Z",
            "end": "2026-09-10T10:00:00Z",
        }))
        .unwrap();
        let app = App::new(
            Config::default(),
            Snapshot {
                calendars: vec![calendar],
                events: vec![event],
                ..Snapshot::default()
            },
        );
        for query in [
            "/calendar:8F3A2C1E-UPPER-CASE",
            "/calendar:8f3a2c1e-upper-case",
            "/calendar:\"Team Work\"",
            "/calendar:\"team work\" planning",
        ] {
            assert_eq!(app.search_results_for(query).len(), 1, "{query}");
        }
        assert!(app.search_results_for("/calendar:other").is_empty());
    }
}
