//! The fixed palette. The color roles use the ANSI colors, so that the terminal theme sets the
//! look. Only the weekend shade and the today shade are fixed colors.

use jiff::civil::{Date, Weekday};
use ratatui::style::{Color, Modifier, Style};
use tuilibr::frame;

/// The color roles of the interface. Every value is an ANSI color or `Reset`, which the
/// terminal theme defines.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    /// Primary text: the terminal foreground.
    pub text: Color,
    /// Secondary text.
    pub muted: Color,
    /// Everything active: the selected row, the focus and the prompt. It is the accent of
    /// tuilibr, so that every app of the family highlights alike.
    pub accent: Color,
    /// The color of a calendar without a usable color. It is content, not a highlight.
    pub fallback: Color,
    /// Today: its header, its block and the line of the current time.
    pub today: Color,
    /// Positive state: granted permissions, enabled calendars, notices.
    pub success: Color,
    /// Errors and destructive confirmations.
    pub error: Color,
    /// Block borders.
    pub border: Color,
    /// Subtle separators: the rule between the two Fortnight grids and the month grid. Dimmer
    /// than the text.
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
    accent: frame::accent(),
    fallback: Color::Blue,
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
pub const fn palette() -> &'static Palette {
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
pub(super) fn is_weekend(date: Date) -> bool {
    matches!(date.weekday(), Weekday::Saturday | Weekday::Sunday)
}

/// The style of a selected row, the active date and the highlighted list item: the selection
/// of tuilibr, the black of the palette on the accent.
pub(super) const fn selection_style() -> Style {
    frame::selection()
}

/// The style of the drag preview: the selection of tuilibr in bold.
pub(super) const fn accent_style() -> Style {
    frame::selection().add_modifier(Modifier::BOLD)
}

/// The style of an active label or prompt: the accent color in bold.
pub(super) fn active_style() -> Style {
    Style::default()
        .fg(frame::accent())
        .add_modifier(Modifier::BOLD)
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

/// The style of a section title: yellow in bold, like the headings of the tuilibr help. A title
/// is no active state, so it does not take the accent.
pub(super) fn heading_style() -> Style {
    Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD)
}

/// The style of a title that stands out from the body text: the text color in bold.
pub(super) fn emphasis_style() -> Style {
    Style::default()
        .fg(palette().text)
        .add_modifier(Modifier::BOLD)
}

/// Gives the color of a granted or an enabled state, and the muted color of the opposite.
pub(super) const fn permission_color(allowed: bool) -> Color {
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
pub(super) const fn selected_color(color: Color) -> Color {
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
    fn black_has_no_luminance_and_white_has_the_full_luminance() {
        assert!(luminance(0, 0, 0).abs() < f64::EPSILON);
        assert!((luminance(255, 255, 255) - 1.0).abs() < 1e-9);
        // The dark channels take the linear part of the curve.
        assert!((luminance(10, 10, 10) - 10.0 / 255.0 / 12.92).abs() < 1e-9);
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
    fn the_active_styles_take_the_accent_of_tuilibr() {
        assert_eq!(palette().accent, frame::accent());
        assert_eq!(selection_style(), frame::selection());
        assert_eq!(selection_style().bg, Some(frame::accent()));
        assert_eq!(accent_style().bg, Some(frame::accent()));
        assert_eq!(accent_style().fg, Some(Color::Black));
        assert_eq!(active_style().fg, Some(frame::accent()));
        assert_eq!(heading_style().fg, Some(Color::Yellow));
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
