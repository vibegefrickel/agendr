//! The fetched coverage: the UTC ranges that `EventKit` returned without an error. A range
//! without events counts as fetched, so that agendr does not ask for it again.

use anyhow::Result;
use chrono::{DateTime, Utc};
use rusqlite::{Connection, Params, Transaction, params};

use super::{Cache, DateRange};

impl Cache {
    /// Deletes the events and the coverage outside `[start, end)`. Gives the number of deleted
    /// events.
    pub fn prune_outside(&self, start: DateTime<Utc>, end: DateTime<Utc>) -> Result<usize> {
        self.with_connection(|connection| {
            let transaction = connection.transaction()?;
            let removed = transaction.execute(
                "DELETE FROM events WHERE ends_at <= ?1 OR starts_at >= ?2",
                params![start.to_rfc3339(), end.to_rfc3339()],
            )?;
            release_coverage_outside(&transaction, start, end)?;
            transaction.commit()?;
            Ok(removed)
        })
    }

    /// Clips the fetched coverage to `[start, end)` and gives the released parts. The window
    /// refresh does not see changes outside the window, so agendr must fetch these parts again.
    pub fn forget_coverage_outside(
        &self,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<Vec<DateRange>> {
        self.with_connection(|connection| {
            let transaction = connection.transaction()?;
            let released = release_coverage_outside(&transaction, start, end)?;
            transaction.commit()?;
            Ok(released)
        })
    }

    /// Tells if `EventKit` returned every part of `[start, end)`.
    pub fn range_is_fetched(&self, start: DateTime<Utc>, end: DateTime<Utc>) -> Result<bool> {
        if end <= start {
            return Ok(false);
        }
        self.with_connection(|connection| {
            let mut covered_until = start;
            for range in overlapping_ranges(connection, start, end)? {
                let range = parse_range(range)?;
                if range.start > covered_until {
                    return Ok(false);
                }
                covered_until = covered_until.max(range.end);
                if covered_until >= end {
                    return Ok(true);
                }
            }
            Ok(false)
        })
    }

    /// Gives the gaps in the coverage of `[start, end)`. The range loader asks `EventKit` only
    /// for these gaps.
    pub fn missing_ranges(
        &self,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<Vec<DateRange>> {
        if end <= start {
            return Ok(vec![]);
        }
        self.with_connection(|connection| {
            let mut cursor = start;
            let mut missing = Vec::new();
            for range in overlapping_ranges(connection, start, end)? {
                let range = parse_range(range)?;
                if range.start > cursor {
                    missing.push(DateRange {
                        start: cursor,
                        end: range.start.min(end),
                    });
                }
                cursor = cursor.max(range.end);
                if cursor >= end {
                    break;
                }
            }
            if cursor < end {
                missing.push(DateRange { start: cursor, end });
            }
            Ok(missing
                .into_iter()
                .filter(|range| range.end > range.start)
                .collect())
        })
    }

    /// Gives the coverage after `start`, with each range clipped to `start`. The gaps stay out
    /// of the result.
    pub fn fetched_ranges_from(&self, start: DateTime<Utc>) -> Result<Vec<DateRange>> {
        self.with_connection(|connection| {
            select_ranges(
                connection,
                "SELECT starts_at, ends_at FROM fetched_ranges WHERE ends_at > ?1 ORDER BY starts_at, ends_at",
                [start.to_rfc3339()],
            )?
            .into_iter()
            .map(|range| {
                let range = parse_range(range)?;
                Ok(DateRange {
                    start: range.start.max(start),
                    end: range.end,
                })
            })
            .collect()
        })
    }

    /// Adds `[start, end)` to the coverage and merges it with each range that touches it.
    pub(super) fn record_fetched_range(
        transaction: &Transaction<'_>,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    ) -> Result<()> {
        let touching = select_ranges(
            transaction,
            "SELECT starts_at, ends_at FROM fetched_ranges WHERE starts_at <= ?1 AND ends_at >= ?2",
            params![end.to_rfc3339(), start.to_rfc3339()],
        )?;
        let mut merged_start = start;
        let mut merged_end = end;
        for range in touching {
            let range = parse_range(range)?;
            merged_start = merged_start.min(range.start);
            merged_end = merged_end.max(range.end);
        }
        transaction.execute(
            "DELETE FROM fetched_ranges WHERE starts_at <= ?1 AND ends_at >= ?2",
            params![end.to_rfc3339(), start.to_rfc3339()],
        )?;
        transaction.execute(
            "INSERT INTO fetched_ranges(starts_at, ends_at, fetched_at) VALUES(?1, ?2, ?3)",
            params![
                merged_start.to_rfc3339(),
                merged_end.to_rfc3339(),
                Utc::now().to_rfc3339()
            ],
        )?;
        Ok(())
    }
}

/// Removes the coverage outside `[start, end)`, clips a range that crosses an edge and gives the
/// removed parts.
fn release_coverage_outside(
    transaction: &Transaction<'_>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<Vec<DateRange>> {
    let (start_text, end_text) = (start.to_rfc3339(), end.to_rfc3339());
    let mut released = Vec::new();
    let outside = select_ranges(
        transaction,
        "SELECT starts_at, ends_at FROM fetched_ranges WHERE starts_at < ?1 OR ends_at > ?2 ORDER BY starts_at",
        params![start_text, end_text],
    )?;
    for range in outside {
        let range = parse_range(range)?;
        if range.start < start {
            released.push(DateRange {
                start: range.start,
                end: range.end.min(start),
            });
        }
        if range.end > end {
            released.push(DateRange {
                start: range.start.max(end),
                end: range.end,
            });
        }
    }
    transaction.execute(
        "DELETE FROM fetched_ranges WHERE ends_at <= ?1 OR starts_at >= ?2",
        params![start_text, end_text],
    )?;
    transaction.execute(
        "UPDATE OR REPLACE fetched_ranges SET starts_at = ?1 WHERE starts_at < ?1",
        [&start_text],
    )?;
    transaction.execute(
        "UPDATE OR REPLACE fetched_ranges SET ends_at = ?1 WHERE ends_at > ?1",
        [&end_text],
    )?;
    Ok(released)
}

/// Reads the coverage rows that overlap `[start, end)`, in the order of their start.
fn overlapping_ranges(
    connection: &Connection,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
) -> Result<Vec<(String, String)>> {
    select_ranges(
        connection,
        "SELECT starts_at, ends_at FROM fetched_ranges WHERE ends_at > ?1 AND starts_at < ?2 ORDER BY starts_at",
        params![start.to_rfc3339(), end.to_rfc3339()],
    )
}

/// Reads the `(starts_at, ends_at)` rows of a coverage query as text. The callers parse each row
/// only when they reach it, so a loop that stops early does not parse the rest.
fn select_ranges(
    connection: &Connection,
    sql: &str,
    parameters: impl Params,
) -> Result<Vec<(String, String)>> {
    let mut statement = connection.prepare(sql)?;
    let rows = statement
        .query_map(parameters, |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

/// Parses one coverage row. The cache stores the bounds as RFC 3339 text.
fn parse_range((start, end): (String, String)) -> Result<DateRange> {
    Ok(DateRange {
        start: DateTime::parse_from_rfc3339(&start)?.with_timezone(&Utc),
        end: DateTime::parse_from_rfc3339(&end)?.with_timezone(&Utc),
    })
}
