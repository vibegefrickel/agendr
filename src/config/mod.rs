//! `config.toml`: the defaults, the file location and the validation.

use crate::folders::{CONFIG_FILE_VARIABLE, Folders};
use anyhow::{Context, Result};
use jiff::civil::Time;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The seconds between two background refreshes of the visible range.
pub const REFRESH_SECONDS: u64 = 60;
/// The step in minutes that a new time rounds to.
pub const TIME_ROUNDING_MINUTES: u16 = 15;
/// The step in minutes of a keyboard move or resize.
pub const MOVE_STEP_MINUTES: u16 = 15;
/// The number of days before today that the cache keeps.
pub const CACHE_PAST_DAYS: u32 = 365;
/// The number of days after today that the cache keeps.
pub const CACHE_FUTURE_DAYS: u32 = 730;

/// The settings of `config.toml`. A missing key takes its default, and an unknown key is an error.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// The first day of the week, `monday` or `sunday`.
    pub week_start: String,
    /// The clock style of the time text, `12h` or `24h`.
    pub time_format: String,
    /// The defaults for new events.
    pub event: EventConfig,
    /// The hours of the time grid.
    pub timeline: TimelineConfig,
}

/// The defaults of new events.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EventConfig {
    /// The length of a new event in minutes.
    pub default_duration_minutes: u16,
    /// The start time of a new event on a day without a time, "HH:MM".
    pub default_start_time: String,
}

/// The hours of the time grid, like "Day starts at" and "Day ends at" in Calendar.app.
///
/// The window between them fits onto the screen. The rest of the day scrolls.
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
    let time = Time::strptime("%H:%M", value).ok()?;
    u16::try_from(i32::from(time.hour()) * 60 + i32::from(time.minute())).ok()
}

impl Default for EventConfig {
    fn default() -> Self {
        Self {
            default_duration_minutes: 60,
            default_start_time: "09:00".into(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            week_start: "monday".into(),
            time_format: "24h".into(),
            event: EventConfig::default(),
            timeline: TimelineConfig::default(),
        }
    }
}

impl Config {
    /// The active config file. `AGENDR_CONFIG` overrides it for tests and other install paths.
    pub fn path() -> PathBuf {
        std::env::var_os(CONFIG_FILE_VARIABLE).map_or_else(
            || Folders::from_env().config.join("config.toml"),
            PathBuf::from,
        )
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
            self.event.default_duration_minutes > 0,
            "event.default_duration_minutes must be greater than zero"
        );
        let valid_time = Time::strptime("%H:%M", &self.event.default_start_time).is_ok();
        anyhow::ensure!(valid_time, "event.default_start_time must use HH:MM");
        let day_start = clock_minute(&self.timeline.day_start);
        anyhow::ensure!(day_start.is_some(), "timeline.day_start must use HH:MM");
        let day_end = clock_minute(&self.timeline.day_end);
        anyhow::ensure!(day_end.is_some(), "timeline.day_end must use HH:MM");
        anyhow::ensure!(
            day_end > day_start,
            "timeline.day_end must be later than timeline.day_start"
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests;
