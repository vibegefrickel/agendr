//! The fetched coverage: the UTC ranges that `EventKit` returned without an error. A range
//! without events counts as fetched, so that agendr does not ask for it again.

use crate::model::instant;
use anyhow::Result;
use jiff::Timestamp;
use rusqlite::{Connection, Params, Transaction, params};

use super::{Cache, DateRange, queries::advance_revision};

impl Cache {
    /// Deletes the events and the coverage outside `[start, end)`. Gives the number of deleted
    /// events.
    pub fn prune_outside(&self, start: Timestamp, end: Timestamp) -> Result<usize> {
        self.with_connection(|connection| {
            let transaction = connection.transaction()?;
            let removed = delete_events_outside(&transaction, start, end, None)?;
            release_coverage_outside(&transaction, start, end)?;
            transaction.commit()?;
            Ok(removed)
        })
    }

    /// Clips the fetched coverage to `[start, end)` and gives the released parts. It deletes the
    /// events outside `[start, end)` too, except the events that overlap `keep`.
    ///
    /// The window refresh does not see changes outside the window. Without the delete, search
    /// finds an event that the store deleted. The caller fetches `keep` again, so the view keeps
    /// its events until the new ones come.
    pub fn prune_outside_keeping(
        &self,
        start: Timestamp,
        end: Timestamp,
        keep: Option<DateRange>,
    ) -> Result<Vec<DateRange>> {
        self.with_connection(|connection| {
            let transaction = connection.transaction()?;
            delete_events_outside(&transaction, start, end, keep)?;
            let released = release_coverage_outside(&transaction, start, end)?;
            transaction.commit()?;
            Ok(released)
        })
    }

    /// Removes `[start, end)` from the coverage and keeps the parts before and after it. A
    /// failed refresh calls it, so that the next view fetches the range again.
    pub fn forget_coverage(&self, start: Timestamp, end: Timestamp) -> Result<()> {
        if end <= start {
            return Ok(());
        }
        self.with_connection(|connection| {
            let transaction = connection.transaction()?;
            let overlapping = overlapping_ranges(&transaction, start, end)?;
            transaction.execute(
                "DELETE FROM fetched_ranges WHERE starts_at < ?2 AND ends_at > ?1",
                params![instant::rfc3339(start), instant::rfc3339(end)],
            )?;
            for range in overlapping {
                let range = parse_range(range)?;
                let kept = [(range.start, range.end.min(start)), (range.start.max(end), range.end)];
                for (kept_start, kept_end) in kept {
                    if kept_start < kept_end {
                        transaction.execute(
                            "INSERT INTO fetched_ranges(starts_at, ends_at, fetched_at) VALUES(?1, ?2, ?3)",
                            params![
                                instant::rfc3339(kept_start),
                                instant::rfc3339(kept_end),
                                instant::rfc3339(Timestamp::now())
                            ],
                        )?;
                    }
                }
            }
            transaction.commit()?;
            Ok(())
        })
    }

    /// Tells if `EventKit` returned every part of `[start, end)`.
    #[cfg(test)]
    pub fn range_is_fetched(&self, start: Timestamp, end: Timestamp) -> Result<bool> {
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
    pub fn missing_ranges(&self, start: Timestamp, end: Timestamp) -> Result<Vec<DateRange>> {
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
    pub fn fetched_ranges_from(&self, start: Timestamp) -> Result<Vec<DateRange>> {
        self.with_connection(|connection| {
            select_ranges(
                connection,
                "SELECT starts_at, ends_at FROM fetched_ranges WHERE ends_at > ?1 ORDER BY starts_at, ends_at",
                [instant::rfc3339(start)],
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
        start: Timestamp,
        end: Timestamp,
    ) -> Result<()> {
        let touching = select_ranges(
            transaction,
            "SELECT starts_at, ends_at FROM fetched_ranges WHERE starts_at <= ?1 AND ends_at >= ?2",
            params![instant::rfc3339(end), instant::rfc3339(start)],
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
            params![instant::rfc3339(end), instant::rfc3339(start)],
        )?;
        transaction.execute(
            "INSERT INTO fetched_ranges(starts_at, ends_at, fetched_at) VALUES(?1, ?2, ?3)",
            params![
                instant::rfc3339(merged_start),
                instant::rfc3339(merged_end),
                instant::rfc3339(Timestamp::now())
            ],
        )?;
        Ok(())
    }
}

/// Deletes the events that end before `start` or start at `end` or later, except the events
/// that overlap `keep`. A delete advances the cache revision.
fn delete_events_outside(
    transaction: &Transaction<'_>,
    start: Timestamp,
    end: Timestamp,
    keep: Option<DateRange>,
) -> Result<usize> {
    let outside = "(ends_at <= ?1 OR starts_at >= ?2)";
    let (start, end) = (instant::rfc3339(start), instant::rfc3339(end));
    let removed = match keep {
        None => transaction.execute(
            &format!("DELETE FROM events WHERE {outside}"),
            params![start, end],
        )?,
        // The overlap test of `replace_events`, so that a zero-length event at the start stays.
        Some(keep) => transaction.execute(
            &format!(
                "DELETE FROM events WHERE {outside}
                 AND NOT (starts_at < ?4 AND (ends_at > ?3 OR starts_at >= ?3))"
            ),
            params![
                start,
                end,
                instant::rfc3339(keep.start),
                instant::rfc3339(keep.end)
            ],
        )?,
    };
    if removed > 0 {
        advance_revision(transaction)?;
    }
    Ok(removed)
}

/// Removes the coverage outside `[start, end)`, clips a range that crosses an edge and gives the
/// removed parts.
fn release_coverage_outside(
    transaction: &Transaction<'_>,
    start: Timestamp,
    end: Timestamp,
) -> Result<Vec<DateRange>> {
    let (start_text, end_text) = (instant::rfc3339(start), instant::rfc3339(end));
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
    start: Timestamp,
    end: Timestamp,
) -> Result<Vec<(String, String)>> {
    select_ranges(
        connection,
        "SELECT starts_at, ends_at FROM fetched_ranges WHERE ends_at > ?1 AND starts_at < ?2 ORDER BY starts_at",
        params![instant::rfc3339(start), instant::rfc3339(end)],
    )
}

/// Reads the `(starts_at, ends_at)` rows of a coverage query as text. A caller parses a row only
/// when it reaches it. Thus a loop that stops early skips the rest.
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
        start: instant::parse(&start)?,
        end: instant::parse(&end)?,
    })
}
