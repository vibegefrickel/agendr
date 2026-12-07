use crate::model::{Snapshot, instant};
use anyhow::{Context, Result};
use jiff::Timestamp;
use std::path::{Path, PathBuf};

use super::Cache;

/// The files that agendr moved aside after it found SQLite corruption or an unreadable row. agendr does not touch
/// `EventKit` during the recovery. The new cache starts empty and fills on the next refresh.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheRecovery {
    /// The paths of the moved files. They include the database and its side files.
    pub quarantined_paths: Vec<PathBuf>,
}

impl Cache {
    /// Opens the cache and moves a corrupt one aside. Only SQLite corruption and a row that this
    /// build cannot read start a recovery. A permission error or another file system error stays
    /// an error, so that no data goes away without need.
    pub fn open_with_recovery(path: impl AsRef<Path>) -> Result<(Self, Option<CacheRecovery>)> {
        Self::open_with_snapshot(path).map(|((cache, _), recovery)| (cache, recovery))
    }

    /// Opens the cache like `open_with_recovery` and gives the snapshot that the open read, so
    /// that the TUI does not read every row a second time.
    pub fn open_with_snapshot(
        path: impl AsRef<Path>,
    ) -> Result<((Self, Snapshot), Option<CacheRecovery>)> {
        Self::open_with_recovery_using(path, |opened| {
            let cache = Self::open(opened)?;
            // A row from a newer build stops the snapshot, and the cache is disposable.
            let snapshot = cache.load_snapshot()?;
            Ok((cache, snapshot))
        })
    }

    /// Runs the recovery with a given open step. A test uses it to change the files between the
    /// backup and the open.
    pub(super) fn open_with_recovery_using<T>(
        path: impl AsRef<Path>,
        open: impl Fn(&Path) -> Result<T>,
    ) -> Result<(T, Option<CacheRecovery>)> {
        let path = path.as_ref().to_path_buf();
        // When SQLite opens a corrupt database, it can delete an invalid WAL pair. The copies keep
        // every file of the cache for the quarantine.
        let companion_backups = preserve_companion_files(&path)?;
        match open(&path) {
            Ok(cache) => {
                discard_companion_backups(&companion_backups)?;
                Ok((cache, None))
            }
            Err(error) if is_unreadable_cache(&error) => {
                let recovery = quarantine(&path, &companion_backups)?;
                let cache = open(&path)?;
                Ok((cache, Some(recovery)))
            }
            Err(error) => {
                discard_companion_backups(&companion_backups)?;
                Err(error)
            }
        }
    }
}

/// Tells if an open error comes from a damaged database file or from a row that this build
/// cannot read.
pub(super) fn is_unreadable_cache(error: &anyhow::Error) -> bool {
    if error.downcast_ref::<serde_json::Error>().is_some() {
        return true;
    }
    let text = format!("{error:#}").to_ascii_lowercase();
    [
        "file is not a database",
        "database disk image is malformed",
        "database corruption",
        "database malformed",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

/// Copies the `-wal` and `-shm` files before SQLite opens the cache. Gives the pairs of original
/// and copy.
fn preserve_companion_files(path: &Path) -> Result<Vec<(PathBuf, PathBuf)>> {
    let timestamp = recovery_timestamp();
    ["-wal", "-shm"]
        .into_iter()
        .filter_map(|suffix| {
            let original = PathBuf::from(format!("{}{}", path.display(), suffix));
            original.exists().then_some(original)
        })
        .map(|original| {
            let file_name = utf8_file_name(&original)?;
            let parent = original
                .parent()
                .ok_or_else(|| anyhow::anyhow!("cache path has no parent directory"))?;
            let backup = free_path(parent, &format!(".{file_name}.recovery-probe.{timestamp}"));
            std::fs::copy(&original, &backup).with_context(|| {
                format!(
                    "preserving cache companion {} before validation",
                    original.display()
                )
            })?;
            Ok((original, backup))
        })
        .collect()
}

fn discard_companion_backups(backups: &[(PathBuf, PathBuf)]) -> Result<()> {
    for (_, backup) in backups {
        if backup.exists() {
            std::fs::remove_file(backup).with_context(|| {
                format!("discarding temporary cache backup {}", backup.display())
            })?;
        }
    }
    Ok(())
}

/// Moves the database and its companion files aside. If SQLite deleted a companion file, the
/// copy takes its place.
fn quarantine(path: &Path, companion_backups: &[(PathBuf, PathBuf)]) -> Result<CacheRecovery> {
    let timestamp = recovery_timestamp();
    let mut quarantined_paths = Vec::new();
    let mut move_to_quarantine = |source: &Path, file_name: &str| -> Result<()> {
        let parent = source
            .parent()
            .ok_or_else(|| anyhow::anyhow!("cache path has no parent directory"))?;
        let candidate = free_path(parent, &format!("{file_name}.corrupt.{timestamp}"));
        std::fs::rename(source, &candidate)
            .with_context(|| format!("quarantining corrupted cache {}", source.display()))?;
        quarantined_paths.push(candidate);
        Ok(())
    };
    // The path goes through `display()`, as the companion paths do. A path that is not UTF-8
    // then gives a lossy name that does not exist, and the quarantine skips it.
    let source = PathBuf::from(path.display().to_string());
    if source.exists() {
        move_to_quarantine(&source, utf8_file_name(&source)?)?;
    }
    for (original, backup) in companion_backups {
        let file_name = utf8_file_name(original)?;
        if original.exists() {
            move_to_quarantine(original, file_name)?;
            std::fs::remove_file(backup).with_context(|| {
                format!("discarding temporary cache backup {}", backup.display())
            })?;
        } else if backup.exists() {
            move_to_quarantine(backup, file_name)?;
        }
    }
    anyhow::ensure!(
        !quarantined_paths.is_empty(),
        "corrupted cache disappeared before it could be quarantined"
    );
    Ok(CacheRecovery { quarantined_paths })
}

/// Gives a timestamp with nanoseconds, so that two recoveries do not choose the same name.
fn recovery_timestamp() -> String {
    instant::compact(Timestamp::now())
}

/// Gives `parent/name`. If that path exists, gives `parent/name.1`, `parent/name.2` and so on.
pub(super) fn free_path(parent: &Path, name: &str) -> PathBuf {
    let mut candidate = parent.join(name);
    let mut duplicate = 1_u32;
    while candidate.exists() {
        candidate = parent.join(format!("{name}.{duplicate}"));
        duplicate = duplicate.saturating_add(1);
    }
    candidate
}

/// Gives the file name as text, because the recovery names derive from it.
fn utf8_file_name(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| anyhow::anyhow!("cache path has no UTF-8 file name"))
}
