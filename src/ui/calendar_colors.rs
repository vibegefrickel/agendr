//! Maps the calendar colors onto the colors of the terminal theme. The theme defines the
//! sixteen ANSI colors, so an event looks like the rest of the screen. A calendar goes to the
//! chromatic slot with the nearest hue and brightness. When two calendars want one slot, the
//! second takes the nearest free slot, so that the calendars stay apart on the screen.

use super::theme::palette;
use crate::model::{CalendarInfo, Event, parse_hex_color};
use ratatui::style::Color;
use std::collections::HashMap;

/// The twelve chromatic slots of a terminal theme, each with its nominal hue in degrees and
/// its brightness. A theme can shift a hue, but the names keep this order.
const SLOTS: [(Color, i32, bool); 12] = [
    (Color::Red, 0, false),
    (Color::LightRed, 0, true),
    (Color::Yellow, 60, false),
    (Color::LightYellow, 60, true),
    (Color::Green, 120, false),
    (Color::LightGreen, 120, true),
    (Color::Cyan, 180, false),
    (Color::LightCyan, 180, true),
    (Color::Blue, 240, false),
    (Color::LightBlue, 240, true),
    (Color::Magenta, 300, false),
    (Color::LightMagenta, 300, true),
];

/// The cost of the other brightness, in degrees of hue. A hue that is 20 degrees closer wins
/// over the right brightness.
const BRIGHTNESS_COST: i32 = 20;

/// Below this part of the possible chroma, in percent, a color counts as gray.
const GRAY_SATURATION_PERCENT: i32 = 12;

/// The hue and the brightness of a calendar color, or gray.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Tone {
    Chroma { hue: i32, bright: bool },
    Gray { bright: bool },
}

/// Classifies a color by its hue and its lightness, with integer HSL arithmetic.
fn tone_of(red: u8, green: u8, blue: u8) -> Tone {
    let (red, green, blue) = (i32::from(red), i32::from(green), i32::from(blue));
    let max = red.max(green).max(blue);
    let min = red.min(green).min(blue);
    let delta = max - min;
    // The chroma that the lightness allows: full in the middle, none at black and at white.
    let possible = 255 - (max + min - 255).abs();
    let bright = max + min >= 255;
    if delta == 0 || delta * 100 < GRAY_SATURATION_PERCENT * possible {
        return Tone::Gray { bright };
    }
    let hue = if max == red {
        (60 * (green - blue) / delta).rem_euclid(360)
    } else if max == green {
        120 + 60 * (blue - red) / delta
    } else {
        240 + 60 * (red - green) / delta
    };
    Tone::Chroma { hue, bright }
}

/// Gives the distance of a tone to a slot: the hue difference around the circle, plus the
/// cost of the other brightness.
fn distance(tone: Tone, slot_hue: i32, slot_bright: bool) -> i32 {
    let Tone::Chroma { hue, bright } = tone else {
        return i32::MAX;
    };
    let around = (hue - slot_hue).rem_euclid(360);
    around.min(360 - around)
        + if bright == slot_bright {
            0
        } else {
            BRIGHTNESS_COST
        }
}

/// Gives the slots of a tone from the nearest to the farthest.
fn ranked_slots(tone: Tone) -> Vec<Color> {
    let mut slots = SLOTS.to_vec();
    slots.sort_by_key(|(_, hue, bright)| distance(tone, *hue, *bright));
    slots.into_iter().map(|(color, _, _)| color).collect()
}

/// Gives the terminal color of each calendar, by id. The calendars with the best match claim
/// their slot first. A gray calendar gets a gray. A calendar without a valid color gets the
/// accent. When every slot is taken, a calendar shares its nearest slot.
fn calendar_colors(calendars: &[CalendarInfo]) -> HashMap<String, Color> {
    let mut candidates = calendars
        .iter()
        .map(|calendar| {
            let tone = parse_hex_color(&calendar.color)
                .map(|(red, green, blue)| tone_of(red, green, blue));
            let best = tone.map_or(i32::MAX, |tone| {
                SLOTS
                    .iter()
                    .map(|(_, hue, bright)| distance(tone, *hue, *bright))
                    .min()
                    .unwrap_or(i32::MAX)
            });
            (best, calendar.id.as_str(), tone)
        })
        .collect::<Vec<_>>();
    candidates.sort_unstable();
    let mut taken = Vec::new();
    let mut colors = HashMap::new();
    for (_, id, tone) in candidates {
        let color = match tone {
            None => palette().accent,
            // A gray calendar keeps its brightness. Two grays can share a slot.
            Some(Tone::Gray { bright: true }) => Color::Gray,
            Some(Tone::Gray { bright: false }) => Color::DarkGray,
            Some(tone) => {
                let ranked = ranked_slots(tone);
                let color = ranked
                    .iter()
                    .find(|color| !taken.contains(*color))
                    .or(ranked.first())
                    .copied()
                    .unwrap_or(palette().accent);
                taken.push(color);
                color
            }
        };
        colors.insert(id.to_owned(), color);
    }
    colors
}

/// The terminal colors of the calendars for one draw. A renderer builds it once and reads it for
/// each event, because the map costs a sort per calendar.
pub(super) struct CalendarColors(HashMap<String, Color>);

impl CalendarColors {
    /// Builds the colors of these calendars.
    pub(super) fn new(calendars: &[CalendarInfo]) -> Self {
        Self(calendar_colors(calendars))
    }

    /// Gives the color of one calendar, or the accent for a calendar that is not known.
    pub(super) fn of(&self, id: &str) -> Color {
        self.0.get(id).copied().unwrap_or(palette().accent)
    }

    /// Gives the color of the calendar that holds the event.
    pub(super) fn of_event(&self, event: &Event) -> Color {
        self.of(&event.calendar_id)
    }
}

/// Gives the color of one calendar for a single lookup. It builds the whole map, so a renderer
/// with many lookups uses `CalendarColors`.
pub(super) fn calendar_color_of(calendars: &[CalendarInfo], id: &str) -> Color {
    CalendarColors::new(calendars).of(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::CalendarPermissions;

    fn calendar(id: &str, color: &str) -> CalendarInfo {
        CalendarInfo {
            id: id.into(),
            source_id: "source".into(),
            permissions: CalendarPermissions::default(),
            title: id.into(),
            account: "account".into(),
            provider: "mock".into(),
            color: color.into(),
            is_writable: true,
            enabled: true,
        }
    }

    #[test]
    fn a_color_goes_to_the_slot_with_its_hue_and_brightness() {
        let colors = calendar_colors(&[
            calendar("red", "#FF3B30"),
            calendar("green", "#35C759"),
            calendar("blue", "#4C8DFF"),
            calendar("purple", "#AF52DE"),
            calendar("orange", "#FF9500"),
            calendar("teal", "#1C8C9C"),
        ]);
        assert_eq!(colors["red"], Color::LightRed);
        assert_eq!(colors["green"], Color::Green);
        assert_eq!(colors["blue"], Color::LightBlue);
        assert_eq!(colors["purple"], Color::LightMagenta);
        assert_eq!(colors["orange"], Color::LightYellow);
        assert_eq!(colors["teal"], Color::Cyan);
    }

    #[test]
    fn two_calendars_with_one_hue_get_two_slots() {
        let colors = calendar_colors(&[
            calendar("pink", "#FF2D55"),
            calendar("red", "#FF3B30"),
            calendar("blue", "#007AFF"),
            calendar("sky", "#5AC8FA"),
        ]);
        assert_eq!(colors["red"], Color::LightRed);
        assert_eq!(colors["pink"], Color::Red);
        assert_eq!(colors["blue"], Color::LightBlue);
        assert_ne!(colors["sky"], colors["blue"]);
        let mut all = colors.values().collect::<Vec<_>>();
        all.sort_by_key(|color| format!("{color:?}"));
        all.dedup();
        assert_eq!(all.len(), 4, "{colors:?}");
    }

    #[test]
    fn the_thirteenth_chromatic_calendar_shares_its_nearest_slot() {
        let hexes = [
            "#FF0000", "#FF8000", "#FFFF00", "#80FF00", "#00FF00", "#00FF80", "#00FFFF", "#0080FF",
            "#0000FF", "#8000FF", "#FF00FF", "#FF0080", "#FF1010",
        ];
        let calendars = hexes
            .iter()
            .enumerate()
            .map(|(index, hex)| calendar(&format!("c{index:02}"), hex))
            .collect::<Vec<_>>();
        let colors = calendar_colors(&calendars);
        assert_eq!(colors.len(), 13);
        let mut distinct = colors
            .values()
            .map(|color| format!("{color:?}"))
            .collect::<Vec<_>>();
        distinct.sort();
        distinct.dedup();
        assert_eq!(distinct.len(), 12, "one pair shares a slot: {colors:?}");
    }

    #[test]
    fn gray_calendars_take_the_gray_slots_and_a_bad_hex_takes_the_accent() {
        let colors = calendar_colors(&[
            calendar("gray", "#8E8E93"),
            calendar("dark", "#444444"),
            calendar("broken", "#1ä234"),
            calendar("empty", ""),
        ]);
        assert_eq!(colors["gray"], Color::Gray);
        assert_eq!(colors["dark"], Color::DarkGray);
        assert_eq!(colors["broken"], palette().accent);
        assert_eq!(colors["empty"], palette().accent);
        assert_eq!(
            calendar_colors(&[calendar("signed", "#+1+2+3")])["signed"],
            palette().accent
        );
        assert_eq!(calendar_color_of(&[], "none"), palette().accent);
    }

    #[test]
    fn the_colors_of_one_draw_match_the_map_and_give_the_accent_for_an_unknown_id() {
        let calendars = [calendar("home", "#007AFF"), calendar("sky", "#5AC8FA")];
        let colors = CalendarColors::new(&calendars);
        let map = calendar_colors(&calendars);
        assert_eq!(colors.of("home"), map["home"]);
        assert_eq!(colors.of("sky"), map["sky"]);
        assert_ne!(colors.of("home"), colors.of("sky"));
        assert_eq!(colors.of("missing"), palette().accent);
        assert_eq!(calendar_color_of(&calendars, "sky"), colors.of("sky"));
    }

    #[test]
    fn the_tone_reads_the_hue_around_the_circle() {
        assert_eq!(
            tone_of(0xff, 0x00, 0x40),
            Tone::Chroma {
                hue: 345,
                bright: true
            }
        );
        assert_eq!(
            tone_of(0x20, 0x20, 0x80),
            Tone::Chroma {
                hue: 240,
                bright: false
            }
        );
        assert_eq!(tone_of(0x80, 0x80, 0x80), Tone::Gray { bright: true });
        assert_eq!(tone_of(0xff, 0xff, 0xff), Tone::Gray { bright: true });
        assert_eq!(tone_of(0x00, 0x00, 0x00), Tone::Gray { bright: false });
    }
}
