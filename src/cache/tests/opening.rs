use super::*;

#[test]
fn initializes_a_versioned_schema_and_passes_integrity_check() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    assert_eq!(cache.schema_version().unwrap(), CACHE_SCHEMA_VERSION);
    cache.health_check().unwrap();
}

#[test]
fn migrates_a_v1_cache_without_losing_the_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    Cache::open(&path).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "DROP TABLE fetched_ranges;
             ALTER TABLE calendars DROP COLUMN is_default;
             PRAGMA user_version=1;",
        )
        .unwrap();

    let cache = Cache::open(&path).unwrap();
    assert_eq!(cache.schema_version().unwrap(), CACHE_SCHEMA_VERSION);
    cache
        .replace_events(
            "2026-01-01T00:00:00Z".parse().unwrap(),
            "2026-02-01T00:00:00Z".parse().unwrap(),
            &[],
        )
        .unwrap();
    assert!(
        cache
            .range_is_fetched(
                "2026-01-01T00:00:00Z".parse().unwrap(),
                "2026-02-01T00:00:00Z".parse().unwrap(),
            )
            .unwrap()
    );
}

#[test]
fn migrates_a_v3_cache_and_adds_the_default_calendar_column() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    Cache::open(&path).unwrap();
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "ALTER TABLE calendars DROP COLUMN is_default;
             INSERT INTO calendars(id,title,account,provider,color,is_writable,enabled,raw_json)
             VALUES('old','Old','iCloud','iCloud','#112233',1,1,
               '{\"id\":\"old\",\"title\":\"Old\"}');
             PRAGMA user_version=3;",
        )
        .unwrap();
    drop(connection);

    let cache = Cache::open(&path).unwrap();
    assert_eq!(cache.schema_version().unwrap(), CACHE_SCHEMA_VERSION);
    let calendars = cache.load_snapshot().unwrap().calendars;
    assert_eq!(calendars.len(), 1);
    assert!(!calendars[0].is_default);

    let mut calendar = calendars[0].clone();
    calendar.is_default = true;
    cache.save_calendars(&[calendar]).unwrap();
    assert!(cache.load_snapshot().unwrap().calendars[0].is_default);
    let stored: bool = Connection::open(&path)
        .unwrap()
        .query_row(
            "SELECT is_default FROM calendars WHERE id='old'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert!(stored);
}

#[test]
fn refuses_a_future_schema_without_quarantining_or_replacing_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    Cache::open(&path).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute_batch("PRAGMA user_version=5;")
        .unwrap();

    let error = Cache::open_with_recovery(&path).unwrap_err();
    assert!(error.to_string().contains("newer than this agendr release"));
    assert!(path.is_file());
    assert!(std::fs::read_dir(dir.path()).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .contains(".corrupt.")
    }));
}

#[test]
fn quarantines_corrupted_database_and_companion_files_before_recreating_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    std::fs::write(format!("{}-wal", path.display()), "bad wal").unwrap();
    std::fs::write(format!("{}-shm", path.display()), "bad shm").unwrap();

    let (cache, recovery) = Cache::open_with_recovery(&path).unwrap();
    cache.health_check().unwrap();
    assert!(
        path.is_file(),
        "a fresh cache replaces the quarantined file"
    );
    let recovery = recovery.expect("corruption must be reported to the caller");
    assert_eq!(recovery.quarantined_paths.len(), 3);
    for path in recovery.quarantined_paths {
        assert!(path.is_file());
        assert!(path.to_string_lossy().contains(".corrupt."));
    }
    assert!(!PathBuf::from(format!("{}-wal", path.display())).exists());
    assert!(!PathBuf::from(format!("{}-shm", path.display())).exists());
}

#[test]
fn opening_below_a_regular_file_is_an_error_without_recovery() {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("file");
    std::fs::write(&blocker, "").unwrap();
    Cache::open_with_recovery(blocker.join("cache.db")).unwrap_err();
    Cache::open(blocker.join("cache.db")).unwrap_err();
}

#[test]
fn healthy_cache_with_live_companions_opens_and_leaves_no_probe_copies() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    let cache = Cache::open(&path).unwrap();
    cache
        .replace_events(
            "2026-08-21T00:00:00Z".parse().unwrap(),
            "2026-08-22T00:00:00Z".parse().unwrap(),
            &[event("Live")],
        )
        .unwrap();
    // An open connection keeps the -wal and -shm files on disk.
    let holder = Connection::open(&path).unwrap();
    holder
        .query_row("SELECT COUNT(*) FROM events", [], |row| {
            row.get::<_, i64>(0)
        })
        .unwrap();
    assert!(PathBuf::from(format!("{}-wal", path.display())).exists());
    let (reopened, recovery) = Cache::open_with_recovery(&path).unwrap();
    drop(holder);
    assert_eq!(recovery, None);
    assert_eq!(reopened.load_snapshot().unwrap().events.len(), 1);
    let leftovers = std::fs::read_dir(dir.path())
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.contains("recovery-probe"))
        .collect::<Vec<_>>();
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

#[test]
fn corrupt_cache_without_companions_moves_one_file_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Kalender ü.sqlite3");
    std::fs::write(&path, "kein SQLite 🙈").unwrap();
    let (cache, recovery) = Cache::open_with_recovery(&path).unwrap();
    let recovery = recovery.unwrap();
    assert_eq!(recovery.quarantined_paths.len(), 1);
    assert!(
        recovery.quarantined_paths[0]
            .to_string_lossy()
            .contains("Kalender ü.sqlite3.corrupt.")
    );
    assert_eq!(
        std::fs::read_to_string(&recovery.quarantined_paths[0]).unwrap(),
        "kein SQLite 🙈"
    );
    assert_eq!(cache.stats().unwrap().event_count, 0);
}

#[test]
fn a_readable_cache_with_a_broken_index_moves_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    drop(Cache::open(&path).unwrap());
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "INSERT INTO fetched_ranges VALUES ('a', 'z', 'now'), ('b', 'y', 'now');
             PRAGMA writable_schema=ON;
             UPDATE sqlite_schema
                SET sql = 'CREATE INDEX fetched_ranges_cover_idx ON fetched_ranges(ends_at, starts_at)'
              WHERE name = 'fetched_ranges_cover_idx';
             PRAGMA writable_schema=OFF;",
        )
        .unwrap();
    drop(connection);

    let (cache, recovery) = Cache::open_with_recovery(&path).unwrap();

    assert_eq!(recovery.unwrap().quarantined_paths.len(), 1);
    cache.health_check().unwrap();
    assert_eq!(cache.stats().unwrap().fetched_range_count, 0);
}

#[test]
fn a_cache_with_a_row_that_this_build_cannot_read_moves_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    drop(Cache::open(&path).unwrap());
    let connection = Connection::open(&path).unwrap();
    connection
        .execute_batch(
            "INSERT INTO events(id,calendar_id,title,starts_at,ends_at,search_text,raw_json)
                 VALUES('newer','cal-1','x','2026','2026','x','{\"availability\":\"new\"}');",
        )
        .unwrap();
    drop(connection);

    let (cache, recovery) = Cache::open_with_recovery(&path).unwrap();

    assert_eq!(recovery.unwrap().quarantined_paths.len(), 1);
    assert!(cache.load_snapshot().unwrap().events.is_empty());
}

#[test]
fn the_open_gives_the_snapshot_that_it_read() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    let stored = event("Standup");
    Cache::open(&path)
        .unwrap()
        .replace_events(stored.start, stored.end, std::slice::from_ref(&stored))
        .unwrap();

    let ((cache, snapshot), recovery) = Cache::open_with_snapshot(&path).unwrap();

    assert!(recovery.is_none());
    assert_eq!(snapshot.events, cache.load_snapshot().unwrap().events);
    assert_eq!(snapshot.events.len(), 1);
}

#[test]
fn only_sqlite_corruption_messages_count_as_corruption() {
    for text in [
        "file is not a database",
        "Database Disk Image Is Malformed",
        "opening cache: database corruption at page 4",
    ] {
        assert!(
            is_unreadable_cache(&anyhow::anyhow!(text.to_owned())),
            "{text}"
        );
    }
    for text in ["permission denied", "disk I/O error", "database is locked"] {
        assert!(
            !is_unreadable_cache(&anyhow::anyhow!(text.to_owned())),
            "{text}"
        );
    }
}

/// Gives the sorted file names in `directory`.
fn file_names(directory: &Path) -> Vec<String> {
    let mut names = std::fs::read_dir(directory)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    names.sort();
    names
}

#[test]
fn an_unreadable_companion_file_stops_the_open_before_sqlite_reads_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    let wal = PathBuf::from(format!("{}-wal", path.display()));
    std::fs::create_dir(&wal).unwrap();

    let error = Cache::open_with_recovery(&path).unwrap_err();

    assert_eq!(
        format!("{error:#}"),
        format!(
            "preserving cache companion {} before validation: the source path is neither a \
             regular file nor a symlink to a regular file",
            wal.display()
        )
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"not a sqlite database");
    assert_eq!(
        file_names(dir.path()),
        ["cache.sqlite3", "cache.sqlite3-wal"]
    );
}

#[test]
fn a_companion_file_that_sqlite_keeps_moves_aside_with_the_corrupt_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    // A database that is not in WAL mode never opens its `-shm` file, so SQLite keeps it.
    let shm = PathBuf::from(format!("{}-shm", path.display()));
    std::fs::write(&shm, "orphan shm").unwrap();
    let shm_inode = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&shm).unwrap());

    let (cache, recovery) = Cache::open_with_recovery(&path).unwrap();

    cache.health_check().unwrap();
    let quarantined = recovery.unwrap().quarantined_paths;
    let quarantined_names = quarantined
        .iter()
        .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    let timestamp = quarantined_names[0]
        .strip_prefix("cache.sqlite3.corrupt.")
        .unwrap();
    assert_eq!(
        quarantined_names,
        [
            format!("cache.sqlite3.corrupt.{timestamp}"),
            format!("cache.sqlite3-shm.corrupt.{timestamp}"),
        ]
    );
    assert_eq!(
        std::fs::read(&quarantined[0]).unwrap(),
        b"not a sqlite database"
    );
    assert_eq!(std::fs::read(&quarantined[1]).unwrap(), b"orphan shm");
    // The original file moves, not the probe copy.
    assert_eq!(
        std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&quarantined[1]).unwrap()),
        shm_inode
    );
    // The probe copy goes away. Only the new cache and the quarantine stay.
    assert_eq!(
        file_names(dir.path()),
        [
            "cache.sqlite3".to_owned(),
            format!("cache.sqlite3-shm.corrupt.{timestamp}"),
            format!("cache.sqlite3.corrupt.{timestamp}"),
        ]
    );
}

/// Replaces each temporary companion copy in `directory` with a directory that is not empty.
/// `remove_file` cannot remove it.
fn block_probe_copy_removal(directory: &Path) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let probe = entry.unwrap().path();
        if probe.to_string_lossy().contains("recovery-probe") {
            std::fs::remove_file(&probe).unwrap();
            std::fs::create_dir(&probe).unwrap();
            std::fs::write(probe.join("keep"), "x").unwrap();
        }
    }
}

fn corruption_error() -> anyhow::Error {
    anyhow::anyhow!("file is not a database")
}

#[test]
fn a_probe_copy_that_cannot_go_away_fails_the_open_of_a_healthy_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "stand-in").unwrap();
    std::fs::write(dir.path().join("cache.sqlite3-wal"), "wal").unwrap();

    let result = Cache::open_with_recovery_using(&path, |opened| {
        block_probe_copy_removal(dir.path());
        Ok(Cache {
            path: opened.to_path_buf(),
            snapshot_revision: Arc::default(),
        })
    });

    let error = result.expect_err("the removal of the copy must fail");
    assert!(
        format!("{error:#}").starts_with("discarding temporary cache backup "),
        "{error:#}"
    );
}

#[test]
fn a_probe_copy_that_cannot_go_away_fails_the_quarantine_of_a_companion() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    std::fs::write(dir.path().join("cache.sqlite3-wal"), "wal").unwrap();

    let result = Cache::open_with_recovery_using(&path, |_| -> Result<Cache> {
        block_probe_copy_removal(dir.path());
        Err(corruption_error())
    });

    let error = result.expect_err("the removal of the copy must fail");
    assert!(
        format!("{error:#}").starts_with("discarding temporary cache backup "),
        "{error:#}"
    );
}

#[test]
fn the_copy_takes_the_place_of_a_companion_that_sqlite_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    let wal = dir.path().join("cache.sqlite3-wal");
    std::fs::write(&wal, "saved wal").unwrap();
    let calls = std::cell::Cell::new(0_u32);

    let (_cache, recovery) = Cache::open_with_recovery_using(&path, |opened| {
        calls.set(calls.get() + 1);
        if calls.get() == 1 {
            // SQLite does the same with an invalid WAL.
            std::fs::remove_file(&wal).unwrap();
            Err(corruption_error())
        } else {
            Ok(Cache {
                path: opened.to_path_buf(),
                snapshot_revision: Arc::default(),
            })
        }
    })
    .unwrap();

    let quarantined = recovery.unwrap().quarantined_paths;
    assert_eq!(quarantined.len(), 2);
    let wal_copy = quarantined
        .iter()
        .find(|moved| {
            moved
                .to_string_lossy()
                .contains("cache.sqlite3-wal.corrupt.")
        })
        .expect("the copy of the WAL must be in the quarantine");
    assert_eq!(std::fs::read(wal_copy).unwrap(), b"saved wal");
    assert_eq!(
        file_names(dir.path()).len(),
        2,
        "{:?}",
        file_names(dir.path())
    );
}

#[test]
fn a_database_that_cannot_move_aside_is_an_error() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    let writable = std::fs::metadata(dir.path()).unwrap().permissions();
    std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o500)).unwrap();

    let result =
        Cache::open_with_recovery_using(&path, |_| -> Result<Cache> { Err(corruption_error()) });

    std::fs::set_permissions(dir.path(), writable).unwrap();
    let error = result.expect_err("the rename must fail");
    assert!(
        format!("{error:#}").starts_with("quarantining corrupted cache "),
        "{error:#}"
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"not a sqlite database");
}

#[test]
fn free_path_counts_up_until_the_name_is_free() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(free_path(dir.path(), "name"), dir.path().join("name"));
    std::fs::write(dir.path().join("name"), "").unwrap();
    assert_eq!(free_path(dir.path(), "name"), dir.path().join("name.1"));
    std::fs::write(dir.path().join("name.1"), "").unwrap();
    assert_eq!(free_path(dir.path(), "name"), dir.path().join("name.2"));
}

/// Removes the probe copies of the companion files, as a cleanup between the copy and the
/// discard can do.
fn remove_probe_copies(directory: &Path) {
    for entry in std::fs::read_dir(directory).unwrap() {
        let probe = entry.unwrap().path();
        if probe.to_string_lossy().contains("recovery-probe") {
            std::fs::remove_file(&probe).unwrap();
        }
    }
}

#[test]
fn a_probe_copy_that_vanished_before_the_discard_is_no_error() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "stand-in").unwrap();
    std::fs::write(dir.path().join("cache.sqlite3-wal"), "wal").unwrap();

    let (_cache, recovery) = Cache::open_with_recovery_using(&path, |opened| {
        remove_probe_copies(dir.path());
        Ok(Cache {
            path: opened.to_path_buf(),
            snapshot_revision: Arc::default(),
        })
    })
    .unwrap();

    assert_eq!(recovery, None);
    assert_eq!(
        file_names(dir.path()),
        ["cache.sqlite3", "cache.sqlite3-wal"]
    );
}

#[test]
fn a_database_that_sqlite_deleted_leaves_its_companions_to_the_quarantine() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    std::fs::write(dir.path().join("cache.sqlite3-wal"), "wal").unwrap();
    let calls = std::cell::Cell::new(0_u32);

    let (_cache, recovery) = Cache::open_with_recovery_using(&path, |opened| {
        calls.set(calls.get() + 1);
        if calls.get() == 1 {
            std::fs::remove_file(&path).unwrap();
            Err(corruption_error())
        } else {
            Ok(Cache {
                path: opened.to_path_buf(),
                snapshot_revision: Arc::default(),
            })
        }
    })
    .unwrap();

    let quarantined = recovery.unwrap().quarantined_paths;
    assert_eq!(quarantined.len(), 1, "{quarantined:?}");
    assert!(
        quarantined[0]
            .to_string_lossy()
            .contains("cache.sqlite3-wal.corrupt."),
        "{quarantined:?}"
    );
    assert_eq!(std::fs::read(&quarantined[0]).unwrap(), b"wal");
    assert_eq!(file_names(dir.path()).len(), 1);
}

#[test]
fn a_companion_whose_copy_also_vanished_is_skipped() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.sqlite3");
    std::fs::write(&path, "not a sqlite database").unwrap();
    let wal = dir.path().join("cache.sqlite3-wal");
    std::fs::write(&wal, "wal").unwrap();
    let calls = std::cell::Cell::new(0_u32);

    let (_cache, recovery) = Cache::open_with_recovery_using(&path, |opened| {
        calls.set(calls.get() + 1);
        if calls.get() == 1 {
            std::fs::remove_file(&wal).unwrap();
            remove_probe_copies(dir.path());
            Err(corruption_error())
        } else {
            Ok(Cache {
                path: opened.to_path_buf(),
                snapshot_revision: Arc::default(),
            })
        }
    })
    .unwrap();

    let quarantined = recovery.unwrap().quarantined_paths;
    assert_eq!(quarantined.len(), 1, "{quarantined:?}");
    assert!(
        quarantined[0]
            .to_string_lossy()
            .contains("cache.sqlite3.corrupt."),
        "{quarantined:?}"
    );
    assert_eq!(file_names(dir.path()).len(), 1);
}

#[test]
fn a_second_process_waits_for_a_running_migration() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cache.db");
    Cache::open(&path).unwrap();
    Connection::open(&path)
        .unwrap()
        .execute_batch(
            "ALTER TABLE calendars DROP COLUMN is_default;
             PRAGMA user_version=3;",
        )
        .unwrap();
    let migration = hold_write_lock(
        &path,
        "ALTER TABLE calendars ADD COLUMN is_default INTEGER NOT NULL DEFAULT 0;
         PRAGMA user_version=4;",
        std::time::Duration::from_millis(300),
    );
    let cache = Cache::open(&path).unwrap();
    migration.join().unwrap();
    assert_eq!(cache.schema_version().unwrap(), CACHE_SCHEMA_VERSION);
}
