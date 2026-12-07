//! The search for the `agendr-service` helper binary.

use std::path::{Path, PathBuf};

/// Gives `../libexec/agendr/agendr-service` relative to the binary: the installed layout.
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
/// the same list. Thus a broken install reports the exact path that agendr expected.
pub(crate) fn service_search_paths(configured: Option<&Path>) -> Vec<PathBuf> {
    // The real path finds the libexec of a symlinked binary.
    let executable = std::env::current_exe()
        .ok()
        .map(|executable| executable.canonicalize().unwrap_or(executable));
    // Only a run inside the checkout that built agendr searches its helper builds. A foreign
    // checkout in the current folder could hold a helper that gets the Calendar access.
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let in_checkout = std::env::current_dir()
        .and_then(|folder| folder.canonicalize())
        .is_ok_and(|folder| manifest.canonicalize().is_ok_and(|own| own == folder));
    let checkout = |profile: &str| {
        in_checkout.then(|| {
            manifest
                .join("macos-calendar-service/.build")
                .join(profile)
                .join("agendr-service")
        })
    };
    [
        configured.map(Path::to_path_buf),
        std::env::var_os("AGENDR_SERVICE").map(PathBuf::from),
        executable.as_deref().and_then(installed_service_path),
        // The sibling path lets `target/release/agendr` run from any working directory.
        executable
            .as_deref()
            .and_then(sibling_development_service_path),
        checkout("release"),
        checkout("debug"),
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
