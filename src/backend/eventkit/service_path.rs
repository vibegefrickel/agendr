//! The search for the `carl-service` helper binary.

use std::path::{Path, PathBuf};

/// Gives `../libexec/carl/carl-service` relative to the binary, the layout of an installed carl.
pub(super) fn installed_service_path(executable: &Path) -> Option<PathBuf> {
    executable
        .parent()
        .and_then(Path::parent)
        .map(|prefix| prefix.join("libexec/carl/carl-service"))
}

/// Gives the helper next to the binary, where `just build` puts it.
pub(super) fn sibling_development_service_path(executable: &Path) -> Option<PathBuf> {
    executable
        .parent()
        .map(|parent| parent.join("carl-service"))
}

/// Gives the helper locations in the order of the search. The connection and `carl doctor` use
/// the same list, so that a broken install reports the exact path that carl expected.
pub fn service_search_paths(configured: Option<&Path>) -> Vec<PathBuf> {
    [
        configured.map(Path::to_path_buf),
        std::env::var_os("CARL_SERVICE").map(PathBuf::from),
        std::env::current_exe()
            .ok()
            .and_then(|executable| installed_service_path(&executable)),
        // `just build` puts the helper next to the release binary, so that
        // `target/release/carl` runs from any working directory.
        std::env::current_exe()
            .ok()
            .and_then(|executable| sibling_development_service_path(&executable)),
        // Development builds only. An installed carl finds its helper in libexec above.
        Some(PathBuf::from(
            "macos-calendar-service/.build/release/carl-service",
        )),
        Some(PathBuf::from(
            "macos-calendar-service/.build/debug/carl-service",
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
