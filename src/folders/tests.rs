use super::old_folder::move_old_folder_with;
use super::*;
use std::{collections::HashMap, fs, io, os::unix::fs::PermissionsExt as _};

/// A variable lookup from fixed pairs, so that no test reads the environment.
fn vars(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> + use<> {
    let map: HashMap<String, OsString> = pairs
        .iter()
        .map(|(name, value)| ((*name).to_owned(), OsString::from(value)))
        .collect();
    move |name| map.get(name).cloned()
}

/// The three new folders below `root`, as below a home folder.
fn xdg_folders(root: &Path) -> Folders {
    Folders::from_vars(vars(&[("HOME", root.to_str().unwrap())]))
}

/// Writes `files` with their names as the content.
fn write_files(folder: &Path, files: &[&str]) {
    fs::create_dir_all(folder).unwrap();
    for name in files {
        fs::write(folder.join(name), name).unwrap();
    }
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

#[test]
fn the_old_folder_is_in_the_application_support_folder() {
    assert_eq!(
        old_folder(vars(&[("HOME", "/Users/someone")])),
        Some(PathBuf::from(
            "/Users/someone/Library/Application Support/agendr"
        ))
    );
    assert_eq!(old_folder(vars(&[])), None);
}

#[test]
fn an_override_of_the_data_folder_or_the_config_file_stops_the_move() {
    for variable in ["AGENDR_DATA_DIR", "AGENDR_CONFIG"] {
        let lookup = vars(&[("HOME", "/Users/someone"), (variable, "/tmp/override")]);
        assert_eq!(old_folder(lookup), None, "{variable}");
    }
}

#[test]
fn each_kind_of_file_moves_to_its_new_folder_and_the_empty_old_folder_goes() {
    let home = tempfile::tempdir().unwrap();
    let old = home.path().join("old");
    let names = [
        "agendr.log",
        "agendr.log.1",
        "cache.sqlite3",
        "cache.sqlite3-shm",
        "cache.sqlite3-wal",
        "cache.sqlite3.corrupt.1700000000",
        "config.toml",
    ];
    write_files(&old, &names);
    let folders = xdg_folders(home.path());

    let moves = move_old_folder(&old, &folders);

    for name in names {
        let folder = match name {
            "config.toml" => &folders.config,
            _ if name.starts_with("cache") => &folders.cache,
            _ => &folders.log,
        };
        assert_eq!(fs::read_to_string(folder.join(name)).unwrap(), name);
        assert!(moves.contains(&FolderMove::Moved {
            from: old.join(name),
            to: folder.join(name),
        }));
    }
    assert!(!old.exists());
    assert_eq!(moves.last(), Some(&FolderMove::RemovedOldFolder(old)));
    assert_eq!(moves.len(), names.len() + 1);
}

#[test]
fn when_both_exist_the_new_folder_wins_and_the_old_files_stay() {
    let home = tempfile::tempdir().unwrap();
    let old = home.path().join("old");
    write_files(&old, &["config.toml", "cache.sqlite3", "agendr.log"]);
    let folders = xdg_folders(home.path());
    // The config folder is a symlink to the dotfiles, as on the machine of the maintainer. It
    // holds no config.toml, and agendr still writes nothing through it.
    let dotfiles = home.path().join("Dotfiles/agendr");
    fs::create_dir_all(&dotfiles).unwrap();
    fs::create_dir_all(folders.config.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(&dotfiles, &folders.config).unwrap();
    write_files(&folders.cache, &["cache.sqlite3"]);
    fs::write(folders.cache.join("cache.sqlite3"), "new").unwrap();

    let moves = move_old_folder(&old, &folders);

    assert_eq!(
        moves,
        [
            FolderMove::Moved {
                from: old.join("agendr.log"),
                to: folders.log.join("agendr.log"),
            },
            FolderMove::BothExist {
                old: old.join("cache.sqlite3"),
                new: folders.cache.clone(),
            },
            FolderMove::BothExist {
                old: old.join("config.toml"),
                new: folders.config.clone(),
            },
        ]
    );
    assert_eq!(fs::read_dir(&dotfiles).unwrap().count(), 0);
    assert_eq!(
        fs::read_to_string(folders.cache.join("cache.sqlite3")).unwrap(),
        "new"
    );
    assert!(old.join("config.toml").is_file());
    assert!(old.join("cache.sqlite3").is_file());
}

#[test]
fn a_config_folder_without_a_config_file_takes_the_old_config_file() {
    let home = tempfile::tempdir().unwrap();
    let old = home.path().join("old");
    write_files(&old, &["config.toml"]);
    let folders = xdg_folders(home.path());
    fs::create_dir_all(&folders.config).unwrap();

    let moves = move_old_folder(&old, &folders);

    assert_eq!(
        fs::read_to_string(folders.config.join("config.toml")).unwrap(),
        "config.toml"
    );
    assert!(matches!(moves.first(), Some(FolderMove::Moved { .. })));
}

#[test]
fn a_config_folder_with_a_config_file_keeps_it() {
    let home = tempfile::tempdir().unwrap();
    let old = home.path().join("old");
    write_files(&old, &["config.toml"]);
    let folders = xdg_folders(home.path());
    fs::create_dir_all(&folders.config).unwrap();
    fs::write(folders.config.join("config.toml"), "new").unwrap();

    let moves = move_old_folder(&old, &folders);

    assert_eq!(
        fs::read_to_string(folders.config.join("config.toml")).unwrap(),
        "new"
    );
    assert!(old.join("config.toml").is_file());
    assert!(matches!(moves.as_slice(), [FolderMove::BothExist { .. }]));
}

#[test]
fn both_exist_is_a_warning_only_in_the_run_that_moved_a_file() {
    use tracing::Level;
    let kept = FolderMove::BothExist {
        old: "/old/config.toml".into(),
        new: "/new".into(),
    };
    let moved = FolderMove::Moved {
        from: "/old/agendr.log".into(),
        to: "/new/agendr.log".into(),
    };
    let failed = FolderMove::Failed {
        from: "/old/a".into(),
        to: "/new/a".into(),
        error: "denied".into(),
    };
    assert_eq!(kept.level(true), Level::WARN);
    assert_eq!(kept.level(false), Level::DEBUG);
    assert_eq!(moved.level(true), Level::WARN);
    assert_eq!(failed.level(false), Level::ERROR);
    let stays = FolderMove::OldStays {
        from: "/old/a".into(),
        to: "/new/a".into(),
        error: "denied".into(),
    };
    assert_eq!(stays.level(false), Level::WARN);
}

#[test]
fn a_symlink_that_points_nowhere_counts_as_a_new_folder_that_exists() {
    let home = tempfile::tempdir().unwrap();
    let old = home.path().join("old");
    write_files(&old, &["config.toml"]);
    let folders = xdg_folders(home.path());
    fs::create_dir_all(folders.config.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink(home.path().join("missing"), &folders.config).unwrap();

    let moves = move_old_folder(&old, &folders);

    assert!(matches!(moves.as_slice(), [FolderMove::BothExist { .. }]));
    assert!(!home.path().join("missing").exists());
}

#[test]
fn when_no_old_folder_exists_nothing_happens() {
    let home = tempfile::tempdir().unwrap();
    let folders = xdg_folders(home.path());

    assert_eq!(move_old_folder(&home.path().join("old"), &folders), []);
    assert_eq!(fs::read_dir(home.path()).unwrap().count(), 0);
}

#[test]
fn an_unknown_file_keeps_the_old_folder() {
    let home = tempfile::tempdir().unwrap();
    let old = home.path().join("old");
    write_files(&old, &["agendr.log", ".DS_Store"]);
    let folders = xdg_folders(home.path());

    let moves = move_old_folder(&old, &folders);

    assert_eq!(moves.len(), 1);
    assert!(old.join(".DS_Store").is_file());
    assert!(folders.log.join("agendr.log").is_file());
    assert!(!folders.cache.exists());
    assert!(!folders.config.exists());
}

/// A rename that fails as across two volumes.
fn other_volume(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::ErrorKind::CrossesDevices.into())
}

#[test]
fn on_another_volume_the_file_is_copied_and_then_deleted() {
    let home = tempfile::tempdir().unwrap();
    let old = home.path().join("old");
    write_files(&old, &["cache.sqlite3"]);
    let folders = xdg_folders(home.path());

    let moves = move_old_folder_with(&old, &folders, other_volume);

    assert_eq!(
        fs::read_to_string(folders.cache.join("cache.sqlite3")).unwrap(),
        "cache.sqlite3"
    );
    assert!(!old.exists());
    assert!(matches!(moves.first(), Some(FolderMove::Moved { .. })));
}

#[test]
fn a_failed_copy_keeps_the_old_file() {
    let home = tempfile::tempdir().unwrap();
    let old = home.path().join("old");
    write_files(&old, &["cache.sqlite3"]);
    let file = old.join("cache.sqlite3");
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    let folders = xdg_folders(home.path());

    let moves = move_old_folder_with(&old, &folders, other_volume);

    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "cache.sqlite3");
    assert!(!folders.cache.join("cache.sqlite3").exists());
    assert!(matches!(moves.as_slice(), [FolderMove::Failed { .. }]));
}

#[test]
fn a_copy_whose_old_file_cannot_go_gives_old_stays() {
    let home = tempfile::tempdir().unwrap();
    let old = home.path().join("old");
    write_files(&old, &["cache.sqlite3"]);
    fs::set_permissions(&old, fs::Permissions::from_mode(0o500)).unwrap();
    let folders = xdg_folders(home.path());

    let moves = move_old_folder_with(&old, &folders, other_volume);

    fs::set_permissions(&old, fs::Permissions::from_mode(0o700)).unwrap();
    assert!(matches!(moves.as_slice(), [FolderMove::OldStays { .. }]));
    assert!(old.join("cache.sqlite3").is_file());
    assert!(folders.cache.join("cache.sqlite3").is_file());
}

#[test]
fn a_rename_error_of_another_kind_keeps_the_old_file_without_a_copy() {
    let home = tempfile::tempdir().unwrap();
    let old = home.path().join("old");
    write_files(&old, &["agendr.log"]);
    let folders = xdg_folders(home.path());

    let moves = move_old_folder_with(&old, &folders, |_, _| {
        Err(io::ErrorKind::PermissionDenied.into())
    });

    assert!(old.join("agendr.log").is_file());
    assert!(!folders.log.join("agendr.log").exists());
    assert!(matches!(moves.as_slice(), [FolderMove::Failed { .. }]));
}

#[test]
fn the_log_text_names_both_paths() {
    let moved = FolderMove::Moved {
        from: "/old/agendr.log".into(),
        to: "/new/agendr.log".into(),
    };
    assert_eq!(
        moved.to_string(),
        "agendr moved /old/agendr.log to /new/agendr.log"
    );
    let kept = FolderMove::BothExist {
        old: "/old/config.toml".into(),
        new: "/new".into(),
    };
    assert_eq!(
        kept.to_string(),
        "/new exists, so agendr keeps it and does not move /old/config.toml"
    );
    let failed = FolderMove::Failed {
        from: "/old/a".into(),
        to: "/new/a".into(),
        error: "denied".into(),
    };
    assert_eq!(
        failed.to_string(),
        "agendr cannot move /old/a to /new/a, the old file stays: denied"
    );
    let stays = FolderMove::OldStays {
        from: "/old/a".into(),
        to: "/new/a".into(),
        error: "denied".into(),
    };
    assert_eq!(
        stays.to_string(),
        "agendr copied /old/a to /new/a, but cannot remove the old file: denied"
    );
    assert_eq!(
        FolderMove::RemovedOldFolder("/old".into()).to_string(),
        "agendr removed the empty folder /old"
    );
}
