use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub theme: String,
    pub week_start: String,
    pub time_format: String,
    pub default_view: String,
    pub show_week_numbers: bool,
    pub refresh_seconds: u64,
    pub backend: String,
    pub service_path: Option<PathBuf>,
    pub event: EventConfig,
    pub cache: CacheConfig,
    pub colors: ColorsConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct EventConfig {
    pub default_duration_minutes: u16,
    pub default_start_time: String,
    pub time_rounding_minutes: u16,
    pub move_step_minutes: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CacheConfig {
    pub past_days: u32,
    pub future_days: u32,
}

/// UI palette as `#rrggbb` strings. Every key is optional; omitted keys keep
/// the built-in dark defaults, so a partial `[colors]` table is enough to
/// re-theme the application.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ColorsConfig {
    /// Base background of every view.
    pub bg: String,
    /// Background of panels, sidebars, and popups.
    pub panel: String,
    /// Primary foreground text.
    pub text: String,
    /// Secondary / de-emphasised text.
    pub muted: String,
    /// Focus colour: active tab, selected day, cursor borders.
    pub accent: String,
    /// Positive state: granted permissions, enabled calendars, status chips.
    pub success: String,
    /// Errors and destructive confirmations.
    pub error: String,
    /// Regular block borders.
    pub border: String,
    /// Subtle separators: footer rule, month grid cell borders.
    pub border_muted: String,
    /// Background of the selected form row or active date cell.
    pub selection: String,
    /// Background of the highlighted row in lists and the command palette.
    pub highlight: String,
    /// Background tint of today's column in the timeline.
    pub today: String,
    /// Hour and half-hour rules in the timeline.
    pub grid: String,
    /// Background band for all-day / multi-day events.
    pub band: String,
    /// Background of the selected all-day / multi-day event.
    pub band_selected: String,
}

impl Default for ColorsConfig {
    fn default() -> Self {
        Self {
            bg: "#0f1116".into(),
            panel: "#181b22".into(),
            text: "#e7eaf0".into(),
            muted: "#80899a".into(),
            accent: "#5e9eff".into(),
            success: "#50cd82".into(),
            error: "#ff5b56".into(),
            border: "#303540".into(),
            border_muted: "#2d313b".into(),
            selection: "#262b35".into(),
            highlight: "#2a2f3a".into(),
            today: "#141b28".into(),
            grid: "#2b2f39".into(),
            band: "#1e222b".into(),
            band_selected: "#323b4a".into(),
        }
    }
}

impl ColorsConfig {
    fn entries(&self) -> [(&'static str, &str); 15] {
        [
            ("bg", &self.bg),
            ("panel", &self.panel),
            ("text", &self.text),
            ("muted", &self.muted),
            ("accent", &self.accent),
            ("success", &self.success),
            ("error", &self.error),
            ("border", &self.border),
            ("border_muted", &self.border_muted),
            ("selection", &self.selection),
            ("highlight", &self.highlight),
            ("today", &self.today),
            ("grid", &self.grid),
            ("band", &self.band),
            ("band_selected", &self.band_selected),
        ]
    }

    fn validate(&self) -> Result<()> {
        for (key, value) in self.entries() {
            anyhow::ensure!(
                parse_hex_color(value).is_some(),
                "colors.{key} must be a \"#rrggbb\" hex colour, got {value:?}"
            );
        }
        Ok(())
    }
}

/// Parses `#rrggbb` (case-insensitive) into an RGB triple; the one color rule of carl.
pub fn parse_hex_color(value: &str) -> Option<(u8, u8, u8)> {
    let hex = value.strip_prefix('#')?;
    // `from_str_radix` accepts a leading sign, so each byte must be a hex digit.
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let component = |range| {
        hex.get(range)
            .and_then(|part| u8::from_str_radix(part, 16).ok())
    };
    Some((component(0..2)?, component(2..4)?, component(4..6)?))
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
            theme: "dark".into(),
            week_start: "monday".into(),
            time_format: "24h".into(),
            default_view: "week".into(),
            show_week_numbers: true,
            refresh_seconds: 60,
            backend: "eventkit".into(),
            service_path: None,
            event: EventConfig::default(),
            cache: CacheConfig::default(),
            colors: ColorsConfig::default(),
        }
    }
}

impl Config {
    /// Configuration directory. An XDG-style `~/.config/carl` (or
    /// `$XDG_CONFIG_HOME/carl`) wins when it already holds a
    /// `config.toml`, so dotfile-managed setups work on macOS too; otherwise
    /// the platform configuration directory is used.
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
            .map(|base| base.join("carl"));
        if let Some(directory) = xdg.filter(|directory| directory.join("config.toml").is_file()) {
            return directory;
        }
        platform.unwrap_or_else(|| PathBuf::from(".")).join("carl")
    }

    pub fn path() -> PathBuf {
        std::env::var_os("CARL_CONFIG")
            .map_or_else(|| Self::directory().join("config.toml"), PathBuf::from)
    }

    pub fn load() -> Result<Self> {
        Self::load_from(&Self::path())
    }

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

    pub fn data_directory() -> PathBuf {
        dirs::data_local_dir()
            .unwrap_or_else(Self::directory)
            .join("carl")
    }

    fn validate(&self) -> Result<()> {
        anyhow::ensure!(
            matches!(self.theme.to_ascii_lowercase().as_str(), "dark" | "light"),
            "theme must be either \"dark\" or \"light\""
        );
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
        anyhow::ensure!(
            self.cache.past_days <= 3650,
            "cache.past_days must not exceed 3650"
        );
        anyhow::ensure!(
            self.cache.future_days <= 3650,
            "cache.future_days must not exceed 3650"
        );
        self.colors.validate()?;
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
    fn merges_partial_colors_with_defaults_and_rejects_invalid_hex() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[colors]\naccent = \"#EA9875\"\n").unwrap();
        let config = Config::load_from(&path).unwrap();
        assert_eq!(config.colors.accent, "#EA9875");
        assert_eq!(config.colors.bg, ColorsConfig::default().bg);
        assert_eq!(
            parse_hex_color(&config.colors.accent),
            Some((0xea, 0x98, 0x75))
        );

        fs::write(&path, "[colors]\nbg = \"red\"\n").unwrap();
        let error = format!("{:#}", Config::load_from(&path).unwrap_err());
        assert!(error.contains("colors.bg"), "{error}");

        fs::write(&path, "[colors]\nunknown_colour = \"#000000\"\n").unwrap();
        assert!(
            Config::load_from(&path)
                .unwrap_err()
                .to_string()
                .contains("unknown field")
        );
    }

    #[test]
    fn parse_hex_color_accepts_only_hash_and_six_hex_digits() {
        assert_eq!(parse_hex_color("#0aFf10"), Some((0x0a, 0xff, 0x10)));
        for invalid in [
            "#+f+f+f", "#-1-1-1", "#+0ff00", "0aff10", "#0aff1", "#0aff100", "#0aff1g", "#1ä234",
            "##0aff1", " #0aff10", "",
        ] {
            assert_eq!(parse_hex_color(invalid), None, "{invalid:?}");
        }
    }

    #[test]
    fn rejects_signed_hex_colors_in_config() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        fs::write(&path, "[colors]\naccent = \"#+f+f+f\"\n").unwrap();
        let error = format!("{:#}", Config::load_from(&path).unwrap_err());
        assert!(error.contains("colors.accent"), "{error}");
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
            "theme = \"LIGHT\"\nweek_start = \"Sunday\"\ntime_format = \"12H\"\n\
             default_view = \"Agenda\"\nbackend = \"Mock\"\n",
        )
        .unwrap();
        assert_eq!(config.week_start, "Sunday");
        assert_eq!(config.backend, "Mock");
    }

    #[test]
    fn rejects_each_invalid_setting_with_its_name() {
        for (text, name) in [
            ("theme = \"solarized\"", "theme"),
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
        fs::create_dir_all(xdg.path().join("carl")).unwrap();
        fs::write(xdg.path().join("carl/config.toml"), "").unwrap();
        let directory = Config::directory_in(
            Some(xdg.path().into()),
            Some("/home/unused".into()),
            Some("/platform".into()),
        );
        assert_eq!(directory, xdg.path().join("carl"));
    }

    #[test]
    fn relative_xdg_directory_is_ignored_in_favor_of_the_home_config_directory() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join(".config/carl")).unwrap();
        fs::write(home.path().join(".config/carl/config.toml"), "").unwrap();
        let directory = Config::directory_in(
            Some("relative/xdg".into()),
            Some(home.path().into()),
            Some("/platform".into()),
        );
        assert_eq!(directory, home.path().join(".config/carl"));
    }

    #[test]
    fn xdg_directory_without_a_config_file_falls_back_to_the_platform_directory() {
        let home = tempfile::tempdir().unwrap();
        fs::create_dir_all(home.path().join(".config/carl")).unwrap();
        assert_eq!(
            Config::directory_in(None, Some(home.path().into()), Some("/platform".into())),
            PathBuf::from("/platform/carl")
        );
        assert_eq!(
            Config::directory_in(None, None, None),
            PathBuf::from("./carl")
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
        assert_eq!(config.colors.band_selected, defaults.colors.band_selected);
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
