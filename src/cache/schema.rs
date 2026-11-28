use anyhow::Result;
use rusqlite::Connection;

use super::Cache;

/// The schema version that this release writes. A change adds a migration step. Never change an
/// old step.
pub(super) const CACHE_SCHEMA_VERSION: u32 = 4;

impl Cache {
    pub(super) fn integrity_check(connection: &mut Connection) -> Result<()> {
        let status: String =
            connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
        // The prefix lets `is_sqlite_corruption` start the recovery for a readable corrupt cache.
        anyhow::ensure!(
            status == "ok",
            "database corruption: SQLite integrity check: {status}"
        );
        Ok(())
    }

    /// Brings the schema to `CACHE_SCHEMA_VERSION`. The migration refuses a cache from a newer
    /// release and leaves it untouched.
    pub(super) fn migrate(connection: &mut Connection) -> Result<()> {
        let version: u32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        anyhow::ensure!(
            version <= CACHE_SCHEMA_VERSION,
            "cache schema version {version} is newer than this agendr release (supports up to {CACHE_SCHEMA_VERSION}); update agendr before opening this cache"
        );
        connection.execute_batch("PRAGMA journal_mode=WAL; PRAGMA foreign_keys=ON;")?;
        if version < 1 {
            migrate_to_v1(connection)?;
        }
        if version < 2 {
            migrate_to_v2(connection)?;
        }
        if version < 3 {
            migrate_to_v3(connection)?;
        }
        if version < 4 {
            migrate_to_v4(connection)?;
        }
        Ok(())
    }
}

/// Creates the calendar, event and metadata tables.
fn migrate_to_v1(connection: &mut Connection) -> Result<()> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "CREATE TABLE IF NOT EXISTS calendars (
                    id TEXT PRIMARY KEY,
                    title TEXT NOT NULL,
                    account TEXT NOT NULL,
                    provider TEXT NOT NULL,
                    color TEXT NOT NULL,
                    is_writable INTEGER NOT NULL,
                    enabled INTEGER NOT NULL DEFAULT 1,
                    raw_json TEXT NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS events (
                    id TEXT PRIMARY KEY,
                    calendar_id TEXT NOT NULL,
                    title TEXT NOT NULL,
                    starts_at TEXT NOT NULL,
                    ends_at TEXT NOT NULL,
                    search_text TEXT NOT NULL,
                    raw_json TEXT NOT NULL
                 );
                 CREATE INDEX IF NOT EXISTS events_range_idx ON events(starts_at, ends_at);
                 CREATE INDEX IF NOT EXISTS events_calendar_idx ON events(calendar_id);
                 CREATE TABLE IF NOT EXISTS metadata (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                 );
                 PRAGMA user_version=1;",
    )?;
    transaction.commit()?;
    Ok(())
}

/// Adds the table of fetched ranges.
fn migrate_to_v2(connection: &Connection) -> Result<()> {
    connection.execute_batch(
        "CREATE TABLE IF NOT EXISTS fetched_ranges (
                    starts_at TEXT NOT NULL,
                    ends_at TEXT NOT NULL,
                    fetched_at TEXT NOT NULL,
                    PRIMARY KEY(starts_at, ends_at)
                 );
                 CREATE INDEX IF NOT EXISTS fetched_ranges_cover_idx ON fetched_ranges(starts_at, ends_at);
                 PRAGMA user_version=2;",
    )?;
    Ok(())
}

/// Clears the events and the coverage, and keeps the calendars and their visibility.
fn migrate_to_v3(connection: &mut Connection) -> Result<()> {
    // v2 used the `EventKit` identifier as the event key. All occurrences of a recurring event
    // share that identifier, so the old rows cannot get an occurrence identity. The next refresh
    // fetches the events again.
    let transaction = connection.transaction()?;
    transaction.execute("DELETE FROM events", [])?;
    transaction.execute("DELETE FROM fetched_ranges", [])?;
    transaction.execute_batch("PRAGMA user_version=3;")?;
    transaction.commit()?;
    Ok(())
}

/// Adds the default-calendar flag. The next calendar refresh fills it.
fn migrate_to_v4(connection: &mut Connection) -> Result<()> {
    let transaction = connection.transaction()?;
    transaction.execute_batch(
        "ALTER TABLE calendars ADD COLUMN is_default INTEGER NOT NULL DEFAULT 0;
         PRAGMA user_version=4;",
    )?;
    transaction.commit()?;
    Ok(())
}
