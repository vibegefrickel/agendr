//! The fixed palette. It uses the ANSI colors, so that the terminal theme sets the look.

use crate::{
    app::App,
    model::{Event, parse_hex_color},
};
use ratatui::style::{Color, Modifier, Style};

/// The color roles of the interface. Every value is an ANSI color or `Reset`, which the
/// terminal theme defines.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Primary text: the terminal foreground.
    pub text: Color,
    /// Secondary text.
    pub muted: Color,
    /// Focus: today, the cursor borders and the popup borders.
    pub accent: Color,
    /// Positive state: granted permissions, enabled calendars, notices.
    pub success: Color,
    /// Errors and destructive confirmations.
    pub error: Color,
    /// Block borders.
    pub border: Color,
    /// Subtle separators: the footer rule and the month grid. Dimmer than the text.
    pub border_muted: Color,
    /// Hour and half-hour rules in the timeline. Dimmer than the text, so events stand out.
    pub grid: Color,
}

/// The one palette of the process.
const PALETTE: Palette = Palette {
    text: Color::Reset,
    muted: Color::DarkGray,
    accent: Color::Blue,
    success: Color::Green,
    error: Color::Red,
    border: Color::Reset,
    border_muted: Color::DarkGray,
    grid: Color::DarkGray,
};

/// The palette that every renderer shares.
pub fn palette() -> &'static Palette {
    &PALETTE
}

/// The style of a selected row, the active date and the highlighted list item. `REVERSED`
/// swaps the terminal colors, so the row is visible in every terminal theme.
pub(super) fn selection_style() -> Style {
    Style::default()
        .fg(palette().text)
        .add_modifier(Modifier::REVERSED)
}

/// The style of today, the drag preview and the selected all-day band: the accent as the
/// background, the terminal background as the text.
pub(super) fn accent_style() -> Style {
    Style::default()
        .fg(palette().accent)
        .add_modifier(Modifier::REVERSED | Modifier::BOLD)
}

/// The style of a section title: the accent color in bold.
pub(super) fn heading_style() -> Style {
    Style::default()
        .fg(palette().accent)
        .add_modifier(Modifier::BOLD)
}

/// The style of a title that stands out from the body text: the text color in bold.
pub(super) fn emphasis_style() -> Style {
    Style::default()
        .fg(palette().text)
        .add_modifier(Modifier::BOLD)
}

pub(super) fn permission_color(allowed: bool) -> Color {
    if allowed {
        palette().success
    } else {
        palette().muted
    }
}

/// The style of a timed event block: readable text on the calendar color.
pub(super) fn event_style(color: Color, selected: bool) -> Style {
    let style = match readable_foreground(color) {
        Some(foreground) => Style::default().fg(foreground).bg(color),
        None => Style::default().fg(color).add_modifier(Modifier::REVERSED),
    };
    if selected {
        style.add_modifier(Modifier::BOLD)
    } else {
        style
    }
}

/// The style of the edges of an event box. A selected box gets the full text color in bold.
/// The other boxes get a soft shade between the text and the calendar color, so that the edge
/// separates two boxes without a fight with the title.
pub(super) fn event_edge_style(color: Color, selected: bool) -> Style {
    let style = event_style(color, selected);
    let (Color::Rgb(red, green, blue), Some(text)) = (color, readable_foreground(color)) else {
        return style;
    };
    if selected {
        return style;
    }
    let text_channel = if text == Color::Black { 0 } else { u8::MAX };
    let mid = |channel: u8| channel.midpoint(text_channel);
    style.fg(Color::Rgb(mid(red), mid(green), mid(blue)))
}

/// Gives the color of the calendar that holds the event.
pub(super) fn event_color(app: &App, event: &Event) -> Color {
    calendar_color(
        app.calendar(&event.calendar_id)
            .map(|calendar| calendar.color.as_str()),
    )
}

pub(super) fn calendar_color(hex: Option<&str>) -> Color {
    hex.and_then(parse_hex_color)
        .map_or(palette().accent, |(red, green, blue)| {
            Color::Rgb(red, green, blue)
        })
}

/// The text color that reads on an RGB background. An ANSI color has no known brightness.
fn readable_foreground(color: Color) -> Option<Color> {
    let Color::Rgb(red, green, blue) = color else {
        return None;
    };
    let luminance = (u32::from(red) * 299 + u32::from(green) * 587 + u32::from(blue) * 114) / 1000;
    Some(if luminance > 155 {
        Color::Black
    } else {
        Color::White
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_uses_only_ansi_colors_and_reset() {
        let palette = palette();
        for color in [
            palette.text,
            palette.muted,
            palette.accent,
            palette.success,
            palette.error,
            palette.border,
            palette.border_muted,
            palette.grid,
        ] {
            assert!(
                !matches!(color, Color::Rgb(..) | Color::Indexed(_)),
                "{color:?} is not a terminal color"
            );
        }
        assert_eq!(palette.text, Color::Reset);
        assert_eq!(palette.border, Color::Reset);
        assert_eq!(palette.border_muted, Color::DarkGray);
        assert_eq!(palette.grid, Color::DarkGray);
    }

    #[test]
    fn selection_and_accent_styles_reverse_the_terminal_colors() {
        assert!(selection_style().add_modifier.contains(Modifier::REVERSED));
        assert_eq!(selection_style().bg, None);
        assert!(accent_style().add_modifier.contains(Modifier::REVERSED));
        assert_eq!(accent_style().fg, Some(palette().accent));
    }

    #[test]
    fn event_edge_style_softens_the_edge_and_brightens_it_on_selection() {
        let color = Color::Rgb(0x20, 0x40, 0x60);
        let plain = event_edge_style(color, false);
        assert_eq!(plain.bg, Some(color));
        assert_eq!(plain.fg, Some(Color::Rgb(0x8f, 0x9f, 0xaf)));
        let selected = event_edge_style(color, true);
        assert_eq!(selected.fg, Some(Color::White));
        assert!(selected.add_modifier.contains(Modifier::BOLD));
        let bright = event_edge_style(Color::Rgb(0xf0, 0xf0, 0xf0), false);
        assert_eq!(bright.fg, Some(Color::Rgb(0x78, 0x78, 0x78)));
        assert_eq!(
            event_edge_style(Color::Blue, false),
            event_style(Color::Blue, false)
        );
    }

    #[test]
    fn event_style_reads_on_bright_and_dark_calendar_colors() {
        let bright = event_style(Color::Rgb(0xff, 0xff, 0xff), false);
        assert_eq!(bright.fg, Some(Color::Black));
        let dark = event_style(Color::Rgb(0x10, 0x10, 0x10), true);
        assert_eq!(dark.fg, Some(Color::White));
        assert!(dark.add_modifier.contains(Modifier::BOLD));
        let ansi = event_style(Color::Blue, false);
        assert!(ansi.add_modifier.contains(Modifier::REVERSED));
        assert_eq!(ansi.bg, None);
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
