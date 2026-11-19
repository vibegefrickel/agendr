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
    /// The first day of the week, `monday` or `sunday`.
    pub week_start: String,
    /// The clock style of the time text, `12h` or `24h`.
    pub time_format: String,
    /// The seconds between two background refreshes of the visible range.
    pub refresh_seconds: u64,
    /// The calendar source, `eventkit` or `mock`.
    pub backend: String,
    /// The path of the helper. If it is `None`, agendr searches for the helper.
    pub service_path: Option<PathBuf>,
    /// The defaults for new events.
    pub event: EventConfig,
    /// The size of the disk cache window.
    pub cache: CacheConfig,
    /// The hours of the time grid.
    pub timeline: TimelineConfig,
}

/// The defaults of new events and the steps of the time keys.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EventConfig {
    /// The length of a new event in minutes.
    pub default_duration_minutes: u16,
    /// The start time of a new event on a day without a time, "HH:MM".
    pub default_start_time: String,
    /// The step in minutes that a new time rounds to.
    pub time_rounding_minutes: u16,
    /// The step in minutes of a keyboard move or resize.
    pub move_step_minutes: u16,
}

/// The hours of the time grid, like "Day starts at" and "Day ends at" in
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
    /// The number of days before today that the cache keeps.
    pub past_days: u32,
    /// The number of days after today that the cache keeps.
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

    /// The active config file. `AGENDR_CONFIG` overrides it for tests and other install paths.
    pub fn path() -> PathBuf {
        std::env::var_os("AGENDR_CONFIG")
            .map_or_else(|| Self::directory().join("config.toml"), PathBuf::from)
    }

    /// Loads the active config file.
    pub fn load() -> Result<Self> {
        Self::load_from(&Self::path())
    }

    /// Loads `path` and rejects values that the app cannot use. A missing file gives the defaults.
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
mod tests;
