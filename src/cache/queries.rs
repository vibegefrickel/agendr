//! Reads and writes of the calendar, event and metadata rows. Each row keeps the full JSON of
//! its model value, so a read gives back what the helper sent.

use crate::model::instant;
use anyhow::Result;
use jiff::{Timestamp, civil::Date};
use rusqlite::{Connection, OptionalExtension, params};

use super::Cache;
use crate::model::{AuthorizationStatus, CalendarInfo, Event, Snapshot};

impl Cache {
    /// Reads every calendar and event and the stored metadata. An unreadable metadata value
    /// falls back to its default. An unreadable row fails the read.
    pub fn load_snapshot(&self) -> Result<Snapshot> {
        self.with_connection(|connection| {
            let calendars = {
                let mut statement = connection
                    .prepare("SELECT raw_json, enabled FROM calendars ORDER BY account, title")?;
                statement
                    .query_map([], |row| {
                        let raw: String = row.get(0)?;
                        let enabled: bool = row.get(1)?;
                        Ok((raw, enabled))
                    })?
                    .map(|row| -> Result<CalendarInfo> {
                        let (raw, enabled) = row?;
                        let mut calendar: CalendarInfo = serde_json::from_str(&raw)?;
                        calendar.enabled = enabled;
                        Ok(calendar)
                    })
                    .collect::<Result<Vec<_>>>()?
            };
            let events = {
                let mut statement =
                    connection.prepare("SELECT raw_json FROM events ORDER BY starts_at, title")?;
                statement
                    .query_map([], |row| row.get::<_, String>(0))?
                    .map(|row| -> Result<Event> { Ok(serde_json::from_str(&row?)?) })
                    .collect::<Result<Vec<_>>>()?
            };
            let authorization = metadata_value(connection, "authorization")?
                .and_then(|value| serde_json::from_str(&value).ok())
                .unwrap_or_default();
            let updated_at = metadata_value(connection, "updated_at")?
                .and_then(|value| instant::parse(&value).ok());
            Ok(Snapshot {
                calendars,
                events,
                authorization,
                updated_at,
            })
        })
    }

    /// Reads one cached event by its id, so that an event change does not parse the whole cache.
    pub fn event(&self, id: &str) -> Result<Option<Event>> {
        self.with_connection(|connection| {
            connection
                .query_row("SELECT raw_json FROM events WHERE id = ?1", [id], |row| {
                    row.get::<_, String>(0)
                })
                .optional()?
                .map(|raw| Ok(serde_json::from_str(&raw)?))
                .transpose()
        })
    }

    /// Reads the stored events that overlap one day, for `agendr debug-events`. An all-day event
    /// with valid dates matches by its dates, never by its UTC instants.
    pub fn events_intersecting_diagnostic_day(
        &self,
        start: Timestamp,
        end: Timestamp,
        start_date: Date,
        end_date_exclusive: Date,
    ) -> Result<Vec<Event>> {
        self.with_connection(|connection| {
            let mut statement =
                connection.prepare("SELECT raw_json FROM events ORDER BY starts_at, title")?;
            statement
                .query_map([], |row| row.get::<_, String>(0))?
                .map(|row| -> Result<Option<Event>> {
                    let event: Event = serde_json::from_str(&row?)?;
                    let intersects = if event.all_day_date_range().is_some() {
                        event.all_day_intersects_dates(start_date, end_date_exclusive)
                    } else {
                        event.start < end && event.end > start
                    };
                    Ok(intersects.then_some(event))
                })
                .filter_map(std::result::Result::transpose)
                .collect()
        })
    }

    /// Stores the calendar list of the helper. A calendar that is not in the list goes away
    /// with its events. A known calendar keeps the visibility that the user chose.
    pub fn save_calendars(&self, calendars: &[CalendarInfo]) -> Result<()> {
        self.with_connection(|connection| {
            let transaction = connection.transaction()?;
            for calendar in calendars {
                transaction.execute(
                    "INSERT INTO calendars(id,title,account,provider,color,is_writable,enabled,is_default,raw_json)
                     VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
                     ON CONFLICT(id) DO UPDATE SET title=excluded.title, account=excluded.account,
                       provider=excluded.provider, color=excluded.color,
                       is_writable=excluded.is_writable, is_default=excluded.is_default,
                       raw_json=excluded.raw_json",
                    params![calendar.id, calendar.title, calendar.account, calendar.provider,
                        calendar.color, calendar.is_writable, calendar.enabled,
                        calendar.is_default, serde_json::to_string(calendar)?]
                )?;
            }
            let ids = calendars
                .iter()
                .map(|calendar| calendar.id.as_str())
                .collect::<std::collections::HashSet<_>>();
            let stale = {
                let mut statement = transaction.prepare("SELECT id FROM calendars")?;
                statement
                    .query_map([], |row| row.get::<_, String>(0))?
                    .collect::<rusqlite::Result<Vec<_>>>()?
            };
            for id in stale.into_iter().filter(|id| !ids.contains(id.as_str())) {
                transaction.execute("DELETE FROM calendars WHERE id=?1", [&id])?;
                transaction.execute("DELETE FROM events WHERE calendar_id=?1", [&id])?;
            }
            transaction.commit()?;
            Ok(())
        })
    }

    /// Stores the visibility that the user chose for one calendar.
    pub fn set_calendar_enabled(&self, id: &str, enabled: bool) -> Result<()> {
        self.with_connection(|connection| {
            connection.execute(
                "UPDATE calendars SET enabled=?2 WHERE id=?1",
                params![id, enabled],
            )?;
            Ok(())
        })
    }

    /// Replaces the events that overlap `[start, end)` with the fetched events and records the
    /// range as fetched.
    pub fn replace_events(&self, start: Timestamp, end: Timestamp, events: &[Event]) -> Result<()> {
        self.with_connection(|connection| {
            let transaction = connection.transaction()?;
            // A zero-length event at the range start does not satisfy `ends_at > start`.
            // The `starts_at >= start` term removes it too.
            transaction.execute(
                "DELETE FROM events WHERE starts_at < ?2 AND (ends_at > ?1 OR starts_at >= ?1)",
                params![instant::rfc3339(start), instant::rfc3339(end)]
            )?;
            for event in events {
                transaction.execute(
                    "INSERT OR REPLACE INTO events(id,calendar_id,title,starts_at,ends_at,search_text,raw_json)
                     VALUES(?1,?2,?3,?4,?5,?6,?7)",
                    params![event.id, event.calendar_id, event.title, instant::rfc3339(event.start),
                        instant::rfc3339(event.end), event.searchable_text(None), serde_json::to_string(event)?]
                )?;
            }
            transaction.execute("INSERT OR REPLACE INTO metadata(key,value) VALUES('updated_at',?1)",
                [instant::rfc3339(Timestamp::now())])?;
            Self::record_fetched_range(&transaction, start, end)?;
            transaction.commit()?;
            Ok(())
        })
    }

    /// Stores the Calendar permission that the helper reported.
    pub fn save_authorization(&self, status: AuthorizationStatus) -> Result<()> {
        self.with_connection(|connection| {
            connection.execute(
                "INSERT OR REPLACE INTO metadata(key,value) VALUES('authorization',?1)",
                [serde_json::to_string(&status)?],
            )?;
            Ok(())
        })
    }

    /// Finds up to `limit` events, in the order of their start, whose text or calendar title
    /// holds every word of `query`. The match ignores case.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<Event>> {
        let words = query
            .split_whitespace()
            .map(str::to_lowercase)
            .collect::<Vec<_>>();
        // The loop compares the limit only after a match, so a zero limit returns here.
        if words.is_empty() || limit == 0 {
            return Ok(vec![]);
        }
        self.with_connection(|connection| {
            // The join reads the current calendar title, so a rename needs no row update.
            let mut statement = connection.prepare(
                "SELECT events.raw_json, events.search_text, calendars.title FROM events
                 LEFT JOIN calendars ON calendars.id = events.calendar_id
                 ORDER BY events.starts_at",
            )?;
            let mut found = Vec::new();
            for row in statement.query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, Option<String>>(2)?,
                ))
            })? {
                let (raw, mut text, calendar_title) = row?;
                if let Some(title) = calendar_title {
                    text = format!("{text} {}", title.to_lowercase());
                }
                if words.iter().all(|word| text.contains(word)) {
                    found.push(serde_json::from_str(&raw)?);
                    if found.len() >= limit {
                        break;
                    }
                }
            }
            Ok(found)
        })
    }
}

/// Reads one value of the metadata table. A missing key gives `None`.
fn metadata_value(connection: &Connection, key: &str) -> Result<Option<String>> {
    Ok(connection
        .query_row("SELECT value FROM metadata WHERE key=?1", [key], |row| {
            row.get::<_, String>(0)
        })
        .optional()?)
}
