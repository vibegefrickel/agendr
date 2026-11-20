//! The folders of agendr under the XDG base folders: the config in `~/.config/agendr`, the cache
//! in `~/.cache/agendr` and the log in `~/.local/state/agendr`.
//!
//! Before November 2026, agendr kept the cache, the log and a config file in one folder,
//! `~/Library/Application Support/agendr`. `move_old_folder` moves these files one time.

mod old_folder;
#[cfg(test)]
mod tests;

pub use old_folder::{FolderMove, log_moves, move_old_folder};

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};
use tuilibr::dirs::AppDirs;

/// The name of agendr in the XDG folders.
const APP_NAME: &str = "agendr";

/// The variable that puts the cache and the log in one folder, for tests and other install paths.
const DATA_FOLDER_VARIABLE: &str = "AGENDR_DATA_DIR";

/// The variable with the path of the config file, for tests and other install paths.
pub const CONFIG_FILE_VARIABLE: &str = "AGENDR_CONFIG";

/// The folder of agendr before the XDG folders, below the home folder.
const OLD_FOLDER: &str = "Library/Application Support/agendr";

/// The folders that agendr reads and writes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folders {
    /// The folder of `config.toml`.
    pub config: PathBuf,
    /// The folder of `cache.sqlite3` and the quarantined caches.
    pub cache: PathBuf,
    /// The folder of `agendr.log` and `agendr.log.1`.
    pub log: PathBuf,
}

impl Folders {
    /// The folders from the variables of the process.
    pub fn from_env() -> Self {
        Self::from_vars(|name| std::env::var_os(name))
    }

    /// `from_env` with the variables of `lookup`, so that a test needs no environment.
    ///
    /// `AGENDR_DATA_DIR` puts the cache and the log in one folder. Without `HOME`, the folders
    /// are below `agendr` in the current folder.
    pub fn from_vars(lookup: impl Fn(&str) -> Option<OsString>) -> Self {
        let mut folders = AppDirs::from_vars(APP_NAME, None, &lookup)
            .unwrap_or_else(|_| AppDirs::below(Path::new(APP_NAME), PathBuf::from(".")));
        if let Some(data) = lookup(DATA_FOLDER_VARIABLE) {
            folders = folders.in_one_folder(Path::new(&data));
        }
        Self {
            config: folders.config,
            cache: folders.cache,
            log: folders.state,
        }
    }
}

/// The old folder of agendr, when the one-time move applies. An override of the data folder or
/// the config file stops the move, so that a test never moves the files of the user.
pub fn old_folder(lookup: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if lookup(DATA_FOLDER_VARIABLE).is_some() || lookup(CONFIG_FILE_VARIABLE).is_some() {
        return None;
    }
    AppDirs::from_vars(APP_NAME, None, &lookup)
        .ok()
        .map(|folders| folders.home.join(OLD_FOLDER))
}
