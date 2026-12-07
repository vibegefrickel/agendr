use super::*;
use std::collections::HashMap;

/// A variable lookup from fixed pairs, so that no test reads the environment.
fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + use<> {
    let map: HashMap<String, OsString> = pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), OsString::from(value)))
        .collect();
    move |name| map.get(name).cloned()
}

#[test]
fn the_folders_follow_xdg_below_the_home_folder() {
    assert_eq!(
        Folders::from_vars(vars(&[("HOME", "/Users/someone")])),
        Folders {
            config: "/Users/someone/.config/agendr".into(),
            cache: "/Users/someone/.cache/agendr".into(),
            log: "/Users/someone/.local/state/agendr".into(),
        }
    );
}

#[test]
fn the_xdg_variables_move_the_folders() {
    let folders = Folders::from_vars(vars(&[
        ("HOME", "/Users/someone"),
        ("XDG_CONFIG_HOME", "/xdg/config"),
        ("XDG_CACHE_HOME", "/xdg/cache"),
        ("XDG_STATE_HOME", "relative/state"),
    ]));
    assert_eq!(folders.config, PathBuf::from("/xdg/config/agendr"));
    assert_eq!(folders.cache, PathBuf::from("/xdg/cache/agendr"));
    // A relative value counts as unset.
    assert_eq!(
        folders.log,
        PathBuf::from("/Users/someone/.local/state/agendr")
    );
}

#[test]
fn the_data_folder_variable_holds_the_cache_and_the_log() {
    let folders = Folders::from_vars(vars(&[
        ("HOME", "/Users/someone"),
        ("AGENDR_DATA_DIR", "/tmp/data"),
    ]));
    assert_eq!(
        folders.config,
        PathBuf::from("/Users/someone/.config/agendr")
    );
    assert_eq!(folders.cache, PathBuf::from("/tmp/data"));
    assert_eq!(folders.log, PathBuf::from("/tmp/data"));
}

#[test]
fn without_a_home_folder_the_folders_are_below_the_current_folder() {
    let folders = Folders::from_vars(vars(&[]));
    assert_eq!(folders.config, PathBuf::from("agendr/config"));
    assert_eq!(folders.cache, PathBuf::from("agendr/cache"));
    assert_eq!(folders.log, PathBuf::from("agendr/state"));
}
