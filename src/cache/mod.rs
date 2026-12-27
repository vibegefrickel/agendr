//! The SQLite cache of calendars, events and fetched coverage. `EventKit` holds the real data,
//! so agendr can replace the cache at any time.

mod coverage;
mod queries;
mod recovery;
mod schema;

pub use recovery::CacheRecovery;

use anyhow::{Context, Result};
use jiff::Timestamp;
use rusqlite::{Connection, TransactionBehavior};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, atomic::AtomicU64},
};

/// The path of the cache file. Each call opens its own connection.
#[derive(Debug, Clone)]
pub struct Cache {
    path: PathBuf,
    /// The cache revision of the last snapshot that this value or a clone read. A different
    /// stored revision shows a write of another agendr process.
    snapshot_revision: Arc<AtomicU64>,
}

/// The size and the row counts of the cache, for `agendr cache stats`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheStats {
    /// The size of the cache file and its WAL file in bytes.
    pub bytes: u64,
    /// The number of cached events.
    pub event_count: u64,
    /// The number of cached calendars.
    pub calendar_count: u64,
    /// The earliest start of a cached event as RFC 3339 text. It is `None` for an empty cache.
    pub oldest_event: Option<String>,
    /// The latest end of a cached event as RFC 3339 text. It is `None` for an empty cache.
    pub newest_event: Option<String>,
    /// The schema version of the cache file.
    pub schema_version: u32,
    /// The number of ranges that agendr fetched from `EventKit`.
    pub fetched_range_count: u64,
}

/// A half-open UTC interval `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateRange {
    /// The start of the interval. The interval includes it.
    pub start: Timestamp,
    /// The end of the interval. The interval does not include it.
    pub end: Timestamp,
}

impl Cache {
    /// Opens and migrates the cache. A corrupt cache is an error. `open_with_recovery` moves it
    /// aside.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let cache = Self {
            path,
            snapshot_revision: Arc::default(),
        };
        // The check comes before WAL mode and the migrations. Else SQLite can delete an invalid
        // `-wal` and `-shm` pair before the recovery keeps a copy of it.
        cache.with_connection(|connection| {
            Self::integrity_check(connection)?;
            Self::migrate(connection)
        })?;
        Ok(cache)
    }

    /// Reads the schema version from the SQLite `user_version`.
    pub fn schema_version(&self) -> Result<u32> {
        self.with_connection(|connection| {
            Ok(connection.query_row("PRAGMA user_version", [], |row| row.get(0))?)
        })
    }

    /// Runs the SQLite integrity check.
    pub fn health_check(&self) -> Result<()> {
        self.with_connection(Self::integrity_check)
    }

    /// Reads the size and the row counts.
    pub fn stats(&self) -> Result<CacheStats> {
        self.with_connection(|connection| {
            let event_count = row_count(connection, "events")?;
            let calendar_count = row_count(connection, "calendars")?;
            let (oldest_event, newest_event) = connection.query_row(
                "SELECT MIN(starts_at), MAX(ends_at) FROM events",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )?;
            let fetched_range_count = row_count(connection, "fetched_ranges")?;
            Ok(CacheStats {
                // Another open connection keeps committed pages in the WAL, so the size counts it.
                bytes: file_size(&self.path) + file_size(&self.wal_path()),
                event_count,
                calendar_count,
                oldest_event,
                newest_event,
                schema_version: connection
                    .query_row("PRAGMA user_version", [], |row| row.get(0))?,
                fetched_range_count,
            })
        })
    }

    /// Gives the free pages back to the file system.
    pub fn vacuum(&self) -> Result<()> {
        self.with_connection(|connection| {
            connection.execute_batch("VACUUM")?;
            // The VACUUM writes the new file into the WAL. Only the last connection that closes
            // checkpoints it, so this checkpoint shrinks the file also while agendr runs. A busy
            // reader blocks it, and the file then shrinks later.
            connection.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
            Ok(())
        })
    }

    /// Gives the path of the cache file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Gives the path of the WAL file that SQLite keeps next to the cache file.
    fn wal_path(&self) -> PathBuf {
        let mut path = self.path.clone().into_os_string();
        path.push("-wal");
        PathBuf::from(path)
    }

    fn with_connection<T>(
        &self,
        operation: impl FnOnce(&mut Connection) -> Result<T>,
    ) -> Result<T> {
        let mut connection = Connection::open(&self.path)
            .with_context(|| format!("opening cache {}", self.path.display()))?;
        connection.busy_timeout(std::time::Duration::from_secs(2))?;
        // A deferred transaction that reads first fails at once when another process wrote in
        // between. An immediate transaction waits for the write lock before it reads.
        connection.set_transaction_behavior(TransactionBehavior::Immediate);
        operation(&mut connection)
    }
}

/// Gives the size of a file. A missing file has no size.
fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |metadata| metadata.len())
}

/// Counts the rows of one table. SQLite counts as `i64`, and rusqlite reads no `u64`.
fn row_count(connection: &Connection, table: &str) -> Result<u64> {
    let count: i64 = connection.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
        row.get(0)
    })?;
    Ok(u64::try_from(count)?)
}

#[cfg(test)]
mod tests;
