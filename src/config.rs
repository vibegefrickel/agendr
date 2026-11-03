//! `config.toml`: the defaults, the file location and the validation.

use anyhow::{Context, Result};
use chrono::Timelike;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The settings of `config.toml`. A missing key takes its default, and an unknown key is an error.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub week_start: String,
    pub time_format: String,
    pub default_view: String,
    pub refresh_seconds: u64,
    pub backend: String,
    pub service_path: Option<PathBuf>,
    pub event: EventConfig,
    pub cache: CacheConfig,
    pub timeline: TimelineConfig,
}

/// The defaults of new events and the steps of the time keys.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EventConfig {
    pub default_duration_minutes: u16,
    pub default_start_time: String,
    pub time_rounding_minutes: u16,
    pub move_step_minutes: u16,
}

/// The hours of the Day and Week timeline, like "Day starts at" and "Day ends at" in
/// Calendar.app. The window between them fits onto the screen. The rest of the day scrolls.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TimelineConfig {
    /// The first visible hour, "HH:MM".
    pub day_start: String,
    /// The hour where the fitted window ends, "HH:MM".
    pub day_end: String,
}

impl Default for TimelineConfig {
    fn default() -> Self {
        Self {
            day_start: "08:00".into(),
            day_end: "21:00".into(),
        }
    }
}

impl TimelineConfig {
    /// The minute of the day where the timeline starts. The validation keeps the value parsable.
    pub fn day_start_minute(&self) -> u16 {
        clock_minute(&self.day_start).unwrap_or(8 * 60)
    }

    /// The minutes between the day start and the day end, which the grid fits onto the screen.
    pub fn window_minutes(&self) -> u16 {
        let end = clock_minute(&self.day_end).unwrap_or(21 * 60);
        end.saturating_sub(self.day_start_minute()).max(60)
    }
}

/// Parses "HH:MM" into the minute of the day.
pub fn clock_minute(value: &str) -> Option<u16> {
    let time = chrono::NaiveTime::parse_from_str(value, "%H:%M").ok()?;
    u16::try_from(time.hour() * 60 + time.minute()).ok()
}

/// The days before and after today that the cache keeps.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CacheConfig {
    pub past_days: u32,
    pub future_days: u32,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            past_days: 365,
            future_days: 730,
        }
    }
}

impl Default for EventConfig {
    fn default() -> Self {
        Self {
            default_duration_minutes: 60,
            default_start_time: "09:00".into(),
            time_rounding_minutes: 15,
            move_step_minutes: 15,
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            week_start: "monday".into(),
            time_format: "24h".into(),
            default_view: "week".into(),
            refresh_seconds: 60,
            backend: "eventkit".into(),
            service_path: None,
            event: EventConfig::default(),
            cache: CacheConfig::default(),
            timeline: TimelineConfig::default(),
        }
    }
}

impl Config {
    /// The configuration directory. If `~/.config/agendr` (or `$XDG_CONFIG_HOME/agendr`) holds a
    /// `config.toml`, it wins, so that dotfile setups work on macOS too. Else the platform
    /// directory applies.
    pub fn directory() -> PathBuf {
        Self::directory_in(
            std::env::var_os("XDG_CONFIG_HOME"),
            dirs::home_dir(),
            dirs::config_dir(),
        )
    }

    /// Chooses the directory from given base paths, so that tests need no environment change.
    fn directory_in(
        xdg_config_home: Option<std::ffi::OsString>,
        home: Option<PathBuf>,
        platform: Option<PathBuf>,
    ) -> PathBuf {
        let xdg = xdg_config_home
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .or_else(|| home.map(|home| home.join(".config")))
            .map(|base| base.join("agendr"));
        if let Some(directory) = xdg.filter(|directory| directory.join("config.toml").is_file()) {
            return directory;
        }
        platform
            .unwrap_or_else(|| PathBuf::from("."))
            .join("agendr")
    }

    /// The active config file. `AGENDR_CONFIG` overrides it for tests and packaging.
    pub fn path() -> PathBuf {
        std::env::var_os("AGENDR_CONFIG")
            .map_or_else(|| Self::directory().join("config.toml"), PathBuf::from)
    }

    /// Loads the active config file.
    pub fn load() -> Result<Self> {
        Self::load_from(&Self::path())
    }

    /// Loads and validates `path`. A missing file gives the defaults.
    pub fn load_from(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let text =
            fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let config: Self = toml::from_str(&text)
            .map_err(|error| anyhow::anyhow!("parsing {}: {error}", path.display()))?;
        config
            .validate()
            .map_err(|error| anyhow::anyhow!("validating {}: {error:#}", path.display()))?;
        Ok(config)
    }

    /// If the active config file is missing, writes these settings to it as a start to edit.
    pub fn write_example_if_missing(&self) -> Result<()> {
        self.write_example_at(&Self::path())
    }

    /// Writes the example to a given path, so that tests never touch the real config file.
    fn write_example_at(&self, path: &Path) -> Result<()> {
        if path.exists() {
            return Ok(());
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, toml::to_string_pretty(self)?)
            .with_context(|| format!("writing {}", path.display()))
    }

    /// The directory of the cache and the log.
    pub fn data_directory() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(Self::directory)
            .join("agendr")
    }

    /// Rejects values that the app cannot use, with a message that names the key.
    fn validate(&self) -> Result<()> {
        anyhow::ensure!(
            matches!(
                self.week_start.to_ascii_lowercase().as_str(),
                "monday" | "sunday"
            ),
            "week_start must be either \"monday\" or \"sunday\""
        );
        anyhow::ensure!(
            matches!(
                self.time_format.to_ascii_lowercase().as_str(),
                "12h" | "24h"
            ),
            "time_format must be either \"12h\" or \"24h\""
        );
        anyhow::ensure!(
            matches!(
                self.default_view.to_ascii_lowercase().as_str(),
                "day" | "week" | "month" | "agenda"
            ),
            "default_view must be one of \"day\", \"week\", \"month\", or \"agenda\""
        );
        anyhow::ensure!(
            matches!(
                self.backend.to_ascii_lowercase().as_str(),
                "eventkit" | "mock"
            ),
            "backend must be either \"eventkit\" or \"mock\""
        );
        anyhow::ensure!(
            self.refresh_seconds > 0,
            "refresh_seconds must be greater than zero"
        );
        anyhow::ensure!(
            self.event.default_duration_minutes > 0,
            "event.default_duration_minutes must be greater than zero"
        );
        anyhow::ensure!(
            self.event.time_rounding_minutes > 0,
            "event.time_rounding_minutes must be greater than zero"
        );
        anyhow::ensure!(
            self.event.move_step_minutes > 0,
            "event.move_step_minutes must be greater than zero"
        );
        let valid_time =
            chrono::NaiveTime::parse_from_str(&self.event.default_start_time, "%H:%M").is_ok();
        anyhow::ensure!(valid_time, "event.default_start_time must use HH:MM");
        let day_start = clock_minute(&self.timeline.day_start);
        anyhow::ensure!(day_start.is_some(), "timeline.day_start must use HH:MM");
        let day_end = clock_minute(&self.timeline.day_end);
        anyhow::ensure!(day_end.is_some(), "timeline.day_end must use HH:MM");
        anyhow::ensure!(
            day_end > day_start,
            "timeline.day_end must be later than timeline.day_start"
        );
        anyhow::ensure!(
            self.cache.past_days <= 3650,
            "cache.past_days must not exceed 3650"
        );
        anyhow::ensure!(
            self.cache.future_days <= 3650,
            "cache.future_days must not exceed 3650"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merges_partial_configuration_with_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "default_view = \"agenda\"\nrefresh_seconds = 10\n").unwrap();
        let config = Config::load_from(&path).unwrap();
        assert_eq!(config.default_view, "agenda");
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
        fs::write(&path, "default_view = \"timeline\"\n").unwrap();
        let error = format!("{:#}", Config::load_from(&path).unwrap_err());
        assert!(error.contains("default_view"));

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
        assert_eq!(config.default_view, "week");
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
        let error = format!("{:#}", load_text("default_view = \"week").unwrap_err());
        assert!(
            error.starts_with("parsing ") && error.contains("config.toml"),
            "{error}"
        );
    }

    #[test]
    fn enumerated_settings_accept_any_ascii_case() {
        let config = load_text(
            "week_start = \"Sunday\"\ntime_format = \"12H\"\n\
             default_view = \"Agenda\"\nbackend = \"Mock\"\n",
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
        assert_eq!(config.default_view, defaults.default_view);
        assert_eq!(config.week_start, defaults.week_start);
        assert_eq!(config.event.default_start_time, "09:00");
    }

    #[test]
    fn example_config_never_overwrites_an_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "default_view = \"day\"\n").unwrap();
        Config::default().write_example_at(&path).unwrap();
        assert_eq!(
            fs::read_to_string(&path).unwrap(),
            "default_view = \"day\"\n"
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
}
