use crate::config::{ColorsConfig, parse_hex_color};
use ratatui::style::{Color, Modifier, Style};
use std::sync::{LazyLock, OnceLock};

/// Resolved UI colours. Built once from `[colors]` in the configuration and
/// shared by every renderer through [`palette`].
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub bg: Color,
    pub panel: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub success: Color,
    pub error: Color,
    pub border: Color,
    pub border_muted: Color,
    pub selection: Color,
    pub highlight: Color,
    pub today: Color,
    pub grid: Color,
    pub band: Color,
    pub band_selected: Color,
}

impl Palette {
    /// Converts validated configuration colours. Values that fail to parse
    /// fall back to the built-in default for that key, so rendering never
    /// panics on a malformed palette.
    pub fn from_config(colors: &ColorsConfig) -> Self {
        let defaults = ColorsConfig::default();
        let pick = |value: &str, fallback: &str| {
            // The built-in defaults are valid hex, so `Color::Reset` is unreachable.
            parse_hex_color(value)
                .or_else(|| parse_hex_color(fallback))
                .map_or(Color::Reset, |(red, green, blue)| {
                    Color::Rgb(red, green, blue)
                })
        };
        Self {
            bg: pick(&colors.bg, &defaults.bg),
            panel: pick(&colors.panel, &defaults.panel),
            text: pick(&colors.text, &defaults.text),
            muted: pick(&colors.muted, &defaults.muted),
            accent: pick(&colors.accent, &defaults.accent),
            success: pick(&colors.success, &defaults.success),
            error: pick(&colors.error, &defaults.error),
            border: pick(&colors.border, &defaults.border),
            border_muted: pick(&colors.border_muted, &defaults.border_muted),
            selection: pick(&colors.selection, &defaults.selection),
            highlight: pick(&colors.highlight, &defaults.highlight),
            today: pick(&colors.today, &defaults.today),
            grid: pick(&colors.grid, &defaults.grid),
            band: pick(&colors.band, &defaults.band),
            band_selected: pick(&colors.band_selected, &defaults.band_selected),
        }
    }
}

static PALETTE: OnceLock<Palette> = OnceLock::new();

static DEFAULT_PALETTE: LazyLock<Palette> =
    LazyLock::new(|| Palette::from_config(&ColorsConfig::default()));

/// Installs the palette for this process. Only the first call takes effect;
/// later calls are ignored so tests and renderers see one stable palette.
#[expect(
    clippy::let_underscore_must_use,
    reason = "main installs the palette once; a later call keeps the first palette by design"
)]
pub fn install_palette(palette: Palette) {
    let _ = PALETTE.set(palette);
}

/// The active palette, or the built-in defaults when none was installed.
pub fn palette() -> &'static Palette {
    PALETTE.get().unwrap_or(&DEFAULT_PALETTE)
}

pub(super) fn permission_color(allowed: bool) -> Color {
    if allowed {
        palette().success
    } else {
        palette().muted
    }
}

pub(super) fn event_style(color: Color, selected: bool) -> Style {
    let foreground = readable_foreground(color);
    if selected {
        Style::default()
            .fg(foreground)
            .bg(color)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(foreground).bg(color)
    }
}

pub(super) fn long_event_style(selected: bool) -> Style {
    let band = palette().band;
    if selected {
        Style::default()
            .fg(palette().text)
            .bg(palette().band_selected)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(palette().muted).bg(band)
    }
}

pub(super) fn selection_border_style(color: Color, selected: bool) -> Style {
    Style::default()
        .fg(if selected { palette().text } else { color })
        .add_modifier(if selected {
            Modifier::BOLD
        } else {
            Modifier::empty()
        })
}

pub(super) fn calendar_color(hex: Option<&str>) -> Color {
    hex.and_then(parse_hex_color)
        .map_or(palette().accent, |(red, green, blue)| {
            Color::Rgb(red, green, blue)
        })
}

fn readable_foreground(color: Color) -> Color {
    let Color::Rgb(red, green, blue) = color else {
        return palette().bg;
    };
    let luminance = (u32::from(red) * 299 + u32::from(green) * 587 + u32::from(blue) * 114) / 1000;
    if luminance > 155 {
        palette().bg
    } else {
        palette().text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn palette_returns_default_without_initializing_palette() {
        let _ = palette();
        assert!(PALETTE.get().is_none());
    }

    #[test]
    fn calendar_color_rejects_non_ascii_hex_and_uses_accent() {
        assert_eq!(calendar_color(Some("#1ä234")), palette().accent);
    }

    #[test]
    fn calendar_color_parses_valid_hex_to_rgb() {
        assert_eq!(
            calendar_color(Some("#336699")),
            Color::Rgb(0x33, 0x66, 0x99)
        );
    }

    #[test]
    fn calendar_color_rejects_signed_hex_parts_and_uses_accent() {
        assert_eq!(calendar_color(Some("#+1+2+3")), palette().accent);
    }

    #[test]
    fn calendar_color_missing_value_uses_accent() {
        assert_eq!(calendar_color(None), palette().accent);
    }
}
