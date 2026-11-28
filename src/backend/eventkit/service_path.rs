//! The search for the `agendr-service` helper binary.

use std::path::{Path, PathBuf};

/// Gives `../libexec/agendr/agendr-service` relative to the binary, the layout of an installed agendr.
pub(super) fn installed_service_path(executable: &Path) -> Option<PathBuf> {
    executable
        .parent()
        .and_then(Path::parent)
        .map(|prefix| prefix.join("libexec/agendr/agendr-service"))
}

/// Gives the helper next to the binary, where `just build` puts it.
pub(super) fn sibling_development_service_path(executable: &Path) -> Option<PathBuf> {
    executable
        .parent()
        .map(|parent| parent.join("agendr-service"))
}

/// Gives the helper locations in the order of the search. The connection and `agendr doctor` use
/// the same list, so that a broken install reports the exact path that agendr expected.
pub(crate) fn service_search_paths(configured: Option<&Path>) -> Vec<PathBuf> {
    [
        configured.map(Path::to_path_buf),
        std::env::var_os("AGENDR_SERVICE").map(PathBuf::from),
        std::env::current_exe()
            .ok()
            .and_then(|executable| installed_service_path(&executable)),
        // `just build` puts the helper next to the release binary, so that
        // `target/release/agendr` runs from any working directory.
        std::env::current_exe()
            .ok()
            .and_then(|executable| sibling_development_service_path(&executable)),
        // Development builds only. An installed agendr finds its helper in libexec above.
        Some(PathBuf::from(
            "macos-calendar-service/.build/release/agendr-service",
        )),
        Some(PathBuf::from(
            "macos-calendar-service/.build/debug/agendr-service",
        )),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// Gives the first search path that is a file.
pub fn resolve_service(configured: Option<&Path>) -> Option<PathBuf> {
    service_search_paths(configured)
        .into_iter()
        .find(|path| path.is_file())
}
