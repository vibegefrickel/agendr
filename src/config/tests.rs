use super::*;

#[test]
fn merges_partial_configuration_with_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, "week_start = \"sunday\"\nrefresh_seconds = 10\n").unwrap();
    let config = Config::load_from(&path).unwrap();
    assert_eq!(config.week_start, "sunday");
    assert_eq!(config.refresh_seconds, 10);
    assert_eq!(config.time_format, "24h");
}

#[test]
fn rejects_invalid_event_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, "[event]\ndefault_duration_minutes = 0\n").unwrap();
    assert!(
        Config::load_from(&path)
            .unwrap_err()
            .to_string()
            .contains("validating")
    );
}

#[test]
fn rejects_unknown_and_invalid_top_level_settings_with_field_context() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, "week_start = \"friday\"\n").unwrap();
    assert!(
        Config::load_from(&path)
            .unwrap_err()
            .to_string()
            .contains("week_start")
    );

    fs::write(&path, "unknown_release_setting = true\n").unwrap();
    assert!(
        Config::load_from(&path)
            .unwrap_err()
            .to_string()
            .contains("unknown field")
    );
}

#[test]
fn rejects_invalid_runtime_settings_instead_of_silently_falling_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    // The zoom replaced the views, so the old key is an unknown field.
    fs::write(&path, "default_view = \"week\"\n").unwrap();
    let error = format!("{:#}", Config::load_from(&path).unwrap_err());
    assert!(error.contains("unknown field") && error.contains("default_view"));

    fs::write(&path, "time_format = \"military\"\n").unwrap();
    assert!(format!("{:#}", Config::load_from(&path).unwrap_err()).contains("time_format"));

    fs::write(&path, "refresh_seconds = 0\n").unwrap();
    assert!(format!("{:#}", Config::load_from(&path).unwrap_err()).contains("refresh_seconds"));

    fs::write(&path, "[event]\nunknown_event_setting = 1\n").unwrap();
    assert!(
        Config::load_from(&path)
            .unwrap_err()
            .to_string()
            .contains("unknown field")
    );
}

/// Writes `text` as `config.toml` in a new temporary directory and loads it.
fn load_text(text: &str) -> Result<Config> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("config.toml");
    fs::write(&path, text)?;
    Config::load_from(&path)
}

#[test]
fn missing_config_file_gives_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let config = Config::load_from(&dir.path().join("absent.toml")).unwrap();
    assert_eq!(config.week_start, "monday");
    assert_eq!(config.cache.past_days, 365);
    assert!(config.service_path.is_none());
}

#[test]
fn unreadable_config_path_names_the_path_in_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let error = format!("{:#}", Config::load_from(dir.path()).unwrap_err());
    assert!(error.starts_with("reading "), "{error}");
}

#[test]
fn malformed_toml_is_a_parse_error_with_the_path() {
    let error = format!("{:#}", load_text("week_start = \"monday").unwrap_err());
    assert!(
        error.starts_with("parsing ") && error.contains("config.toml"),
        "{error}"
    );
}

#[test]
fn enumerated_settings_accept_any_ascii_case() {
    let config = load_text(
        "week_start = \"Sunday\"\ntime_format = \"12H\"\n\
         backend = \"Mock\"\n",
    )
    .unwrap();
    assert_eq!(config.week_start, "Sunday");
    assert_eq!(config.backend, "Mock");
}

#[test]
fn the_timeline_window_defaults_to_eight_until_twenty_one() {
    let timeline = Config::default().timeline;
    assert_eq!(timeline.day_start_minute(), 8 * 60);
    assert_eq!(timeline.window_minutes(), 13 * 60);
    let config = load_text("[timeline]\nday_start = \"06:30\"\nday_end = \"18:00\"\n").unwrap();
    assert_eq!(config.timeline.day_start_minute(), 6 * 60 + 30);
    assert_eq!(config.timeline.window_minutes(), 11 * 60 + 30);
}

#[test]
fn rejects_each_invalid_setting_with_its_name() {
    for (text, name) in [
        ("backend = \"caldav\"", "backend"),
        ("week_start = \"\"", "week_start"),
        (
            "[event]\ntime_rounding_minutes = 0",
            "time_rounding_minutes",
        ),
        ("[event]\nmove_step_minutes = 0", "move_step_minutes"),
        (
            "[event]\ndefault_start_time = \"24:00\"",
            "default_start_time",
        ),
        (
            "[event]\ndefault_start_time = \"9 Uhr\"",
            "default_start_time",
        ),
        ("[event]\ndefault_start_time = \"\"", "default_start_time"),
        ("[cache]\npast_days = 3651", "cache.past_days"),
        ("[cache]\nfuture_days = 3651", "cache.future_days"),
        ("[timeline]\nday_start = \"25:00\"", "timeline.day_start"),
        ("[timeline]\nday_end = \"evening\"", "timeline.day_end"),
        (
            "[timeline]\nday_start = \"21:00\"\nday_end = \"08:00\"",
            "timeline.day_end",
        ),
    ] {
        let error = format!("{:#}", load_text(text).unwrap_err());
        assert!(error.contains(name), "{text}: {error}");
    }
}

#[test]
fn accepts_the_limits_of_the_numeric_settings() {
    let config = load_text(
        "refresh_seconds = 1\n[cache]\npast_days = 3650\nfuture_days = 0\n\
         [event]\ndefault_duration_minutes = 65535\ndefault_start_time = \"23:59\"\n",
    )
    .unwrap();
    assert_eq!(config.cache.past_days, 3650);
    assert_eq!(config.cache.future_days, 0);
    assert_eq!(config.event.default_duration_minutes, u16::MAX);
}

#[test]
fn rejects_numbers_outside_the_field_type() {
    for text in [
        "refresh_seconds = -1",
        "[event]\ndefault_duration_minutes = 65536",
    ] {
        let error = format!("{:#}", load_text(text).unwrap_err());
        assert!(error.starts_with("parsing "), "{text}: {error}");
    }
}

#[test]
fn xdg_directory_with_a_config_file_wins_over_the_platform_directory() {
    let xdg = tempfile::tempdir().unwrap();
    fs::create_dir_all(xdg.path().join("agendr")).unwrap();
    fs::write(xdg.path().join("agendr/config.toml"), "").unwrap();
    let directory = Config::directory_in(
        Some(xdg.path().into()),
        Some("/home/unused".into()),
        Some("/platform".into()),
    );
    assert_eq!(directory, xdg.path().join("agendr"));
}

#[test]
fn relative_xdg_directory_is_ignored_in_favor_of_the_home_config_directory() {
    let home = tempfile::tempdir().unwrap();
    fs::create_dir_all(home.path().join(".config/agendr")).unwrap();
    fs::write(home.path().join(".config/agendr/config.toml"), "").unwrap();
    let directory = Config::directory_in(
        Some("relative/xdg".into()),
        Some(home.path().into()),
        Some("/platform".into()),
    );
    assert_eq!(directory, home.path().join(".config/agendr"));
}

#[test]
fn xdg_directory_without_a_config_file_falls_back_to_the_platform_directory() {
    let home = tempfile::tempdir().unwrap();
    fs::create_dir_all(home.path().join(".config/agendr")).unwrap();
    assert_eq!(
        Config::directory_in(None, Some(home.path().into()), Some("/platform".into())),
        PathBuf::from("/platform/agendr")
    );
    assert_eq!(
        Config::directory_in(None, None, None),
        PathBuf::from("./agendr")
    );
}

#[test]
fn example_config_creates_missing_parents_and_loads_back_as_the_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Kalender-ü 📅/nested/config.toml");
    Config::default().write_example_at(&path).unwrap();
    let config = Config::load_from(&path).unwrap();
    let defaults = Config::default();
    assert_eq!(config.time_format, defaults.time_format);
    assert_eq!(config.week_start, defaults.week_start);
    assert_eq!(config.event.default_start_time, "09:00");
}

#[test]
fn example_config_never_overwrites_an_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    fs::write(&path, "week_start = \"sunday\"\n").unwrap();
    Config::default().write_example_at(&path).unwrap();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        "week_start = \"sunday\"\n"
    );
}

#[test]
fn example_config_reports_a_parent_that_is_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("file");
    fs::write(&blocker, "").unwrap();
    assert!(
        Config::default()
            .write_example_at(&blocker.join("config.toml"))
            .is_err()
    );
}

#[test]
fn the_data_directory_is_an_agendr_folder() {
    let directory = Config::data_directory();
    assert_eq!(
        directory.file_name().and_then(|name| name.to_str()),
        Some("agendr")
    );
    assert!(directory.is_absolute(), "{}", directory.display());
}
