//! The fixed palette. The color roles use the ANSI colors, so that the terminal theme sets the
//! look. Only the weekend shade and the today shade are fixed colors.

use super::calendar_colors::calendar_color_of;
use crate::{app::App, model::Event};
use chrono::{Datelike as _, NaiveDate, Weekday};
use ratatui::style::{Color, Modifier, Style};

/// The color roles of the interface. Every value is an ANSI color or `Reset`, which the
/// terminal theme defines.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Primary text: the terminal foreground.
    pub text: Color,
    /// Secondary text.
    pub muted: Color,
    /// Focus: the cursor borders and the popup borders.
    pub accent: Color,
    /// Today: its header, its block and the line of the current time.
    pub today: Color,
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
    /// The background of a Saturday or a Sunday column or cell. This is a fixed shade:
    /// `#1c1c1c` from the 256-color table, a small step above a dark terminal background, so
    /// that the weekend stands out without a color.
    pub weekend: Color,
    /// The background of the today column. This is the second fixed shade: a dark red with
    /// about the luminance of the weekend shade, so that today has the same small contrast
    /// with a hue. The 256-color table has no red this dark, so the shade is a true color.
    pub today_shade: Color,
}

/// The one palette of the process.
const PALETTE: Palette = Palette {
    text: Color::Reset,
    muted: Color::DarkGray,
    accent: Color::Blue,
    today: Color::Red,
    success: Color::Green,
    error: Color::Red,
    border: Color::Reset,
    border_muted: Color::DarkGray,
    grid: Color::DarkGray,
    weekend: Color::Indexed(234),
    today_shade: Color::Rgb(0x2c, 0x17, 0x15),
};

/// The palette that every renderer shares.
pub fn palette() -> &'static Palette {
    &PALETTE
}

/// The background of a weekend column or cell. The glyphs on it keep their own foreground.
pub(super) fn weekend_style() -> Style {
    Style::default().bg(palette().weekend)
}

/// The background of the today column. It wins over the weekend shade.
pub(super) fn today_shade_style() -> Style {
    Style::default().bg(palette().today_shade)
}

/// Tells whether a date is a Saturday or a Sunday.
pub(super) fn is_weekend(date: NaiveDate) -> bool {
    matches!(date.weekday(), Weekday::Sat | Weekday::Sun)
}

/// The style of a selected row, the active date and the highlighted list item. `REVERSED`
/// swaps the terminal colors, so the row is visible in every terminal theme.
pub(super) fn selection_style() -> Style {
    Style::default()
        .fg(palette().text)
        .add_modifier(Modifier::REVERSED)
}

/// The style of the drag preview and the selected all-day band: the accent as the background,
/// the terminal background as the text.
pub(super) fn accent_style() -> Style {
    Style::default()
        .fg(palette().accent)
        .add_modifier(Modifier::REVERSED | Modifier::BOLD)
}

/// The style of the header of today and the `TODAY` block: the today color as the background,
/// the terminal background as the text, like the mode block of the status bar.
pub(super) fn today_style() -> Style {
    Style::default()
        .fg(palette().today)
        .bg(Color::Reset)
        .add_modifier(Modifier::REVERSED | Modifier::BOLD)
}

/// The style of a title block, such as the month name: the text color as the background, like
/// the mode block of the status bar, but without a mode color.
pub(super) fn title_block_style() -> Style {
    Style::default()
        .fg(palette().text)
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

/// Gives the color of a granted or an enabled state, and the muted color of the opposite.
pub(super) fn permission_color(allowed: bool) -> Color {
    if allowed {
        palette().success
    } else {
        palette().muted
    }
}

/// The style of a timed event block: the calendar color as the background, the terminal
/// background as the text. `REVERSED` does this for every theme, because the brightness of a
/// theme color is not known. A selected block takes the partner color in bold.
pub(super) fn event_style(color: Color, selected: bool) -> Style {
    let style = Style::default()
        .bg(Color::Reset)
        .add_modifier(Modifier::REVERSED);
    if selected {
        style.fg(selected_color(color)).add_modifier(Modifier::BOLD)
    } else {
        style.fg(color)
    }
}

/// Gives the background of a selected event block: the partner of its theme color, the bright
/// slot for a normal slot and the normal slot for a bright one. The partner keeps the family of
/// the color and changes its brightness. A color without a partner stays.
pub(super) fn selected_color(color: Color) -> Color {
    match color {
        Color::Red => Color::LightRed,
        Color::LightRed => Color::Red,
        Color::Green => Color::LightGreen,
        Color::LightGreen => Color::Green,
        Color::Yellow => Color::LightYellow,
        Color::LightYellow => Color::Yellow,
        Color::Blue => Color::LightBlue,
        Color::LightBlue => Color::Blue,
        Color::Magenta => Color::LightMagenta,
        Color::LightMagenta => Color::Magenta,
        Color::Cyan => Color::LightCyan,
        Color::LightCyan => Color::Cyan,
        Color::DarkGray => Color::Gray,
        Color::Gray => Color::White,
        other => other,
    }
}

/// Gives the terminal color of the calendar that holds the event, for a single lookup. A
/// renderer with many events uses `CalendarColors`.
pub(super) fn event_color(app: &App, event: &Event) -> Color {
    calendar_color_of(&app.snapshot.calendars, &event.calendar_id)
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
            palette.today,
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

    /// Gives the relative luminance of an sRGB color (WCAG 2.1).
    fn luminance(red: u8, green: u8, blue: u8) -> f64 {
        let linear = |channel: u8| {
            let value = f64::from(channel) / 255.0;
            if value <= 0.040_45 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
    }

    #[test]
    fn the_today_shade_is_a_red_with_the_luminance_of_the_weekend_shade() {
        let Color::Rgb(red, green, blue) = palette().today_shade else {
            panic!("the today shade is a true color");
        };
        assert!(red > green && red > blue);
        // The weekend shade is #1c1c1c. The contrast between the two stays below 1.05:1.
        let weekend = luminance(0x1c, 0x1c, 0x1c);
        let today = luminance(red, green, blue);
        let contrast = (today.max(weekend) + 0.05) / (today.min(weekend) + 0.05);
        assert!(contrast < 1.05, "{contrast}");
        assert_eq!(today_shade_style().bg, Some(palette().today_shade));
    }

    #[test]
    fn the_today_style_reverses_the_today_color_like_the_mode_block() {
        let style = today_style();
        assert_eq!(style.fg, Some(Color::Red));
        assert_eq!(style.bg, Some(Color::Reset));
        assert!(
            style
                .add_modifier
                .contains(Modifier::REVERSED | Modifier::BOLD)
        );
    }

    #[test]
    fn selection_and_accent_styles_reverse_the_terminal_colors() {
        assert!(selection_style().add_modifier.contains(Modifier::REVERSED));
        assert_eq!(selection_style().bg, None);
        assert!(accent_style().add_modifier.contains(Modifier::REVERSED));
        assert_eq!(accent_style().fg, Some(palette().accent));
    }

    #[test]
    fn a_selected_block_takes_the_partner_of_its_color() {
        let pairs = [
            (Color::Yellow, Color::LightYellow),
            (Color::Cyan, Color::LightCyan),
            (Color::Blue, Color::LightBlue),
            (Color::Magenta, Color::LightMagenta),
            (Color::Red, Color::LightRed),
            (Color::Green, Color::LightGreen),
        ];
        for (normal, bright) in pairs {
            assert_eq!(selected_color(normal), bright);
            assert_eq!(selected_color(bright), normal);
        }
        assert_eq!(selected_color(Color::DarkGray), Color::Gray);
        assert_eq!(selected_color(Color::Gray), Color::White);
        assert_eq!(selected_color(Color::Reset), Color::Reset);
        let selected = event_style(Color::Blue, true);
        assert_eq!(selected.fg, Some(Color::LightBlue));
        assert!(
            selected
                .add_modifier
                .contains(Modifier::REVERSED | Modifier::BOLD)
        );
    }

    #[test]
    fn event_style_reverses_the_theme_color_over_the_terminal_background() {
        let style = event_style(Color::LightRed, false);
        assert_eq!(style.fg, Some(Color::LightRed));
        assert_eq!(style.bg, Some(Color::Reset));
        assert!(style.add_modifier.contains(Modifier::REVERSED));
        assert!(!style.add_modifier.contains(Modifier::BOLD));
        assert!(
            event_style(Color::LightRed, true)
                .add_modifier
                .contains(Modifier::BOLD)
        );
    }
}
