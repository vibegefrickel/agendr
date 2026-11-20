//! The one-time move from the old folder to the XDG folders. The old folder held the cache, the
//! log and a config file, so each kind of file moves to its own new folder.

use super::Folders;
use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};
use tracing::Level;
use tuilibr::dirs::{Moved, OtherVolume, move_once_with};

/// One step of the move. The move runs before the logger starts, so the caller logs the steps
/// later.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderMove {
    /// agendr moved the file.
    Moved {
        /// The old file.
        from: PathBuf,
        /// The new file.
        to: PathBuf,
    },
    /// The new folder exists already, so agendr keeps the new folder and the old file.
    BothExist {
        /// The old file that stays.
        old: PathBuf,
        /// The new folder that agendr uses.
        new: PathBuf,
    },
    /// The new file is a complete copy, but agendr cannot remove the old file. The old file
    /// stays.
    OldStays {
        /// The old file that stays.
        from: PathBuf,
        /// The new file.
        to: PathBuf,
        /// The text of the error.
        error: String,
    },
    /// The move failed, and the old file stays.
    Failed {
        /// The old file.
        from: PathBuf,
        /// The new file.
        to: PathBuf,
        /// The text of the error.
        error: String,
    },
    /// The old folder was empty after the move, so agendr removed it.
    RemovedOldFolder(PathBuf),
}

/// Writes the steps of one move to the log. The move runs before the logger starts, so the
/// caller gives the steps later.
pub fn log_moves(moves: &[FolderMove]) {
    let moved = moves
        .iter()
        .any(|step| matches!(step, FolderMove::Moved { .. }));
    for step in moves {
        match step.level(moved) {
            Level::ERROR => tracing::error!("{step}"),
            Level::WARN => tracing::warn!("{step}"),
            _ => tracing::debug!("{step}"),
        }
    }
}

impl FolderMove {
    /// The log level of the step. The default filter shows only warnings, so a move is a
    /// warning: the log must keep where the files went. An old file that stays gives a "both
    /// exist" step at each start, so that step is a warning only in the run that moved a file.
    pub(super) const fn level(&self, moved: bool) -> Level {
        match self {
            Self::Failed { .. } => Level::ERROR,
            Self::BothExist { .. } if !moved => Level::DEBUG,
            _ => Level::WARN,
        }
    }
}

impl fmt::Display for FolderMove {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Moved { from, to } => {
                write!(f, "agendr moved {} to {}", from.display(), to.display())
            }
            Self::BothExist { old, new } => write!(
                f,
                "{} exists, so agendr keeps it and does not move {}",
                new.display(),
                old.display()
            ),
            Self::OldStays { from, to, error } => write!(
                f,
                "agendr copied {} to {}, but cannot remove the old file: {error}",
                from.display(),
                to.display()
            ),
            Self::Failed { from, to, error } => write!(
                f,
                "agendr cannot move {} to {}, the old file stays: {error}",
                from.display(),
                to.display()
            ),
            Self::RemovedOldFolder(folder) => {
                write!(f, "agendr removed the empty folder {}", folder.display())
            }
        }
    }
}

/// The kinds of files in the old folder. Each kind has its own new folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Config,
    Cache,
    Log,
}

impl Kind {
    /// The kind of a file in the old folder, from its name. The cache names include the WAL
    /// pair, the quarantined copies and the recovery backups. Other files stay where they are.
    fn of(name: &str) -> Option<Self> {
        if name == "config.toml" {
            Some(Self::Config)
        } else if name.starts_with("cache.sqlite3") || name.starts_with(".cache.sqlite3") {
            Some(Self::Cache)
        } else if name.starts_with("agendr.log") {
            Some(Self::Log)
        } else {
            None
        }
    }

    /// The new folder of this kind.
    const fn folder(self, folders: &Folders) -> &PathBuf {
        match self {
            Self::Config => &folders.config,
            Self::Cache => &folders.cache,
            Self::Log => &folders.log,
        }
    }

    /// Whether the files of this kind can move. A symlink counts as a folder, also when it points
    /// nowhere: agendr never writes through it. A config folder without `config.toml` takes the
    /// old file, because the old agendr read the old file in that case.
    fn can_move(self, folders: &Folders) -> bool {
        let folder = self.folder(folders);
        match fs::symlink_metadata(folder) {
            Err(_) => true,
            Ok(metadata) => {
                self == Self::Config
                    && metadata.is_dir()
                    && fs::symlink_metadata(folder.join("config.toml")).is_err()
            }
        }
    }
}

/// Moves the files of `old` to `folders`, one kind at a time.
///
/// A kind moves only when its new folder does not exist, or for the config, when its new folder
/// holds no `config.toml`. Else its old files stay. Without the old folder, nothing happens.
pub fn move_old_folder(old: &Path, folders: &Folders) -> Vec<FolderMove> {
    move_old_folder_with(old, folders, |from, to| fs::rename(from, to))
}

/// `move_old_folder` with another rename, so that a test can act as a second volume.
pub(super) fn move_old_folder_with(
    old: &Path,
    folders: &Folders,
    rename: impl Fn(&Path, &Path) -> io::Result<()>,
) -> Vec<FolderMove> {
    let files = files_of(old);
    // All checks run before the first move, so that two kinds can share one new folder.
    let new: Vec<Kind> = [Kind::Config, Kind::Cache, Kind::Log]
        .into_iter()
        .filter(|kind| kind.can_move(folders))
        .collect();
    let mut moves = Vec::new();
    for (kind, file, name) in files {
        let folder = kind.folder(folders);
        if folder == old {
            continue;
        }
        if !new.contains(&kind) {
            moves.push(FolderMove::BothExist {
                old: file,
                new: folder.clone(),
            });
            continue;
        }
        let to = folder.join(name);
        let result = move_once_with(&file, &to, OtherVolume::Copy { remove_old: true }, &rename);
        match result {
            Ok(Moved::Renamed | Moved::Copied) => moves.push(FolderMove::Moved { from: file, to }),
            Ok(Moved::NewExists) => moves.push(FolderMove::BothExist { old: file, new: to }),
            Ok(Moved::CopiedOldStays(error)) => moves.push(FolderMove::OldStays {
                from: file,
                to,
                error: error.to_string(),
            }),
            Ok(Moved::NoOld | Moved::LeftOnOtherVolume) => {}
            Err(error) => moves.push(FolderMove::Failed {
                from: file,
                to,
                error: error.to_string(),
            }),
        }
    }
    let moved = moves
        .iter()
        .any(|step| matches!(step, FolderMove::Moved { .. }));
    if moved && is_empty(old) && fs::remove_dir(old).is_ok() {
        moves.push(FolderMove::RemovedOldFolder(old.to_path_buf()));
    }
    moves
}

/// The files of the old folder that agendr knows, with their kind and name, sorted by name.
fn files_of(old: &Path) -> Vec<(Kind, PathBuf, String)> {
    let Ok(entries) = fs::read_dir(old) else {
        return Vec::new();
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            Some((Kind::of(&name)?, entry.path(), name))
        })
        .collect();
    files.sort_by(|left, right| left.2.cmp(&right.2));
    files
}

/// Whether `folder` exists and holds no entry.
fn is_empty(folder: &Path) -> bool {
    fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none())
}
