use crate::{
    app::Zoom,
    ui::{
        draw,
        test_support::{august_27_mixed_event_app, fixture_local_utc, rendered},
    },
};
use chrono::NaiveDate;
use ratatui::{Terminal, backend::TestBackend, layout::Rect, text::Line, widgets::Padding};

#[test]
fn a_timeline_label_keeps_its_marker_and_the_display_width() {
    assert_eq!(super::fit_timeline_label("▶ Service Review", 1), "▶");
    assert_eq!(super::fit_timeline_label("▶ Service Review", 2), "▶");
    assert_eq!(super::fit_timeline_label("▶ Service Review", 3), "▶ …");
    assert_eq!(
        super::fit_timeline_label("▶ Überprüfung der Service Review", 12),
        "▶ Überprüfu…"
    );
    assert_eq!(super::fit_timeline_label("▶ Service Review", 6), "▶ Ser…");
}

#[test]
fn the_width_of_a_string_counts_emoji_sequences_like_ratatui() {
    assert_eq!(super::display_width("❤️ Party"), 8);
    assert_eq!(super::display_width("👨‍👩‍👧"), 2);
    for text in ["❤️ Party", "👨‍👩‍👧 Family day", "Übergrößenträger"] {
        for max in 0..12 {
            let fitted = super::truncate_display_width(text, max);
            assert!(super::display_width(&fitted) <= max, "{fitted:?} in {max}");
        }
    }
}

#[test]
fn an_edited_value_shows_its_end_within_the_width() {
    assert_eq!(super::tail_display_width("short", 10), "short");
    assert_eq!(super::tail_display_width("0123456789", 6), "…56789");
    assert_eq!(
        super::tail_display_width("first\nsecond line", 8),
        "↵…d line"
    );
    // A note that ends with a line break shows the marker and the empty last line.
    assert_eq!(super::tail_display_width("first\n", 8), "↵");
    assert_eq!(super::tail_display_width("Ünïcödé 🎉🎉🎉", 6), "…🎉🎉");
}

#[test]
fn a_detail_line_keeps_a_space_after_a_long_label() {
    let text = |line: Line<'_>| line.to_string();
    let palette = crate::ui::palette();
    assert_eq!(
        text(super::detail_line("ID", "work", palette.text)),
        "ID            work"
    );
    assert_eq!(
        text(super::detail_line("Event changes", "allowed", palette.text)),
        "Event changes allowed"
    );
    assert_eq!(
        text(super::detail_line(
            "Backend create",
            "supported",
            palette.text
        )),
        "Backend create supported"
    );
}

#[test]
fn words_wrap_at_spaces_and_long_words_break_at_syllables() {
    assert_eq!(
        super::wrap_words("Terminal is too small for the time grid", 36),
        ["Terminal is too small for the time", "grid"]
    );
    assert_eq!(
        super::wrap_words("Resize to at least 80×24", 36),
        ["Resize to at least 80×24"]
    );
    // A long word fills the rest of the line and goes on in the next line.
    assert_eq!(
        super::wrap_words("MT / Physiotherapie", 12),
        ["MT / Physio-", "therapie"]
    );
    // A word that fits a line moves to the next line whole.
    assert_eq!(
        super::wrap_words("MT / Physiotherapie", 16),
        ["MT /", "Physiotherapie"]
    );
    // The rule knows no compounds, so the first break of this word is odd.
    assert_eq!(
        super::wrap_words("Kalenderübersicht ok", 8),
        ["Kalende-", "rüber-", "sicht ok"]
    );
    // A dash or a slash of the word breaks without an added `-`.
    assert_eq!(
        super::wrap_words("Stand-up/Retro", 9),
        ["Stand-up/", "Retro"]
    );
    // A word without a break point breaks at the edge.
    assert_eq!(super::wrap_words("1234567890", 4), ["123-", "456-", "7890"]);
    assert_eq!(super::wrap_words("Abc", 1), ["A", "b", "c"]);
    assert!(super::wrap_words("   ", 10).is_empty());
    assert!(super::wrap_words("Termin", 0).is_empty());
}

#[test]
fn a_cut_label_joins_the_parts_of_a_broken_word_before_the_ellipsis() {
    assert_eq!(
        super::fit_label_lines("MT / Physiotherapie im Zentrum", 12, 3),
        ["MT / Physio-", "therapie im", "Zentrum"]
    );
    assert_eq!(
        super::fit_label_lines("Physiotherapie im Zentrum", 7, 2),
        ["Physio-", "therap…"]
    );
}

#[test]
fn a_blank_hint_leaves_the_bottom_border_closed() {
    let area = Rect::new(0, 0, 20, 5);
    let mut buffer = ratatui::buffer::Buffer::empty(area);
    ratatui::widgets::Widget::render(super::popup_block(" Delete ", " ", area), area, &mut buffer);
    let bottom = (0..20)
        .map(|column| buffer[(column, 4)].symbol())
        .collect::<String>();
    assert_eq!(bottom, format!("└{}┘", "─".repeat(18)));
}

#[test]
fn a_long_hint_drops_its_first_items_and_keeps_the_last() {
    let hint = " e edit · D duplicate · d delete · o open URL/location · j/k scroll · Esc close ";
    assert_eq!(super::fit_hint(hint, 80), hint);
    assert_eq!(
        super::fit_hint(hint, 55),
        " o open URL/location · j/k scroll · Esc close "
    );
    assert_eq!(super::fit_hint(hint, 12), " Esc close ");
    assert_eq!(super::fit_hint(hint, 6), " Esc …");
}

#[test]
fn a_popup_that_crosses_the_edges_of_the_body_moves_into_the_body() {
    let body = Rect::new(0, 3, 80, 19);
    assert_eq!(
        super::fit_into(Rect::new(11, 2, 57, 19), body),
        Rect::new(11, 3, 57, 19)
    );
    assert_eq!(
        super::fit_into(Rect::new(6, 1, 67, 22), body),
        Rect::new(6, 3, 67, 19)
    );
    assert_eq!(
        super::fit_into(Rect::new(10, 5, 50, 10), body),
        Rect::new(10, 5, 50, 10)
    );
}

#[test]
fn a_short_popup_drops_the_vertical_padding() {
    assert_eq!(super::popup_padding(3, 1), Padding::horizontal(1));
    assert_eq!(super::popup_padding(5, 1), Padding::uniform(1));
    assert_eq!(super::popup_padding(19, 16), Padding::horizontal(1));
    assert_eq!(super::popup_padding(20, 16), Padding::uniform(1));
    let block = super::popup_block(" Command Palette ", "", Rect::new(0, 0, 40, 3))
        .padding(super::popup_padding(3, 1));
    assert_eq!(block.inner(Rect::new(0, 0, 40, 3)).height, 1);
}

#[test]
fn the_layout_inner_area_matches_the_drawn_content_block() {
    for area in [
        Rect::new(0, 3, 120, 35),
        Rect::new(28, 3, 92, 35),
        Rect::new(0, 0, 3, 1),
        Rect::new(5, 5, 0, 0),
    ] {
        assert_eq!(
            crate::layout::content_inner(area),
            super::content_block().inner(area),
            "{area:?}"
        );
    }
}

#[tokio::test]
async fn the_status_line_follows_the_active_date_not_a_long_event_start() {
    let mut app = august_27_mixed_event_app().await;
    let long_event = app
        .snapshot
        .events
        .iter_mut()
        .find(|event| event.title == "Maria Fieldstone-Vacation")
        .unwrap();
    long_event.start = fixture_local_utc("2026-07-20 00:00");
    long_event.end = fixture_local_utc("2026-09-02 23:59");
    app.active_date = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();

    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    for zoom in [Zoom::Agenda, Zoom::Month] {
        app.zoom = zoom;
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let screen = rendered(&terminal);
        // The status line names the selected day, not the start of the long event.
        assert!(
            screen.contains(" NORMAL  sel Thu 27 Aug "),
            "{zoom:?}: {screen:?}"
        );
        assert!(!screen.contains("Mon 20 Jul"), "{zoom:?}: {screen:?}");
    }
}

#[test]
fn the_shared_styles_keep_their_colors_and_modifiers() {
    use crate::ui::theme::{emphasis_style, heading_style, palette, selection_style};
    use ratatui::style::{Modifier, Style};
    assert_eq!(
        heading_style(),
        Style::default()
            .fg(palette().accent)
            .add_modifier(Modifier::BOLD)
    );
    assert_eq!(
        emphasis_style(),
        Style::default()
            .fg(palette().text)
            .add_modifier(Modifier::BOLD)
    );
    let style_of = |paragraph: ratatui::widgets::Paragraph<'_>| {
        let mut buffer = ratatui::buffer::Buffer::empty(Rect::new(0, 0, 8, 1));
        ratatui::widgets::Widget::render(paragraph, buffer.area, &mut buffer);
        buffer[(0, 0)].style()
    };
    let selected_label = style_of(super::form_label("A", true));
    assert_eq!(selected_label.fg, Some(palette().accent));
    assert!(selected_label.add_modifier.contains(Modifier::BOLD));
    let plain_label = style_of(super::form_label("A", false));
    assert_eq!(plain_label.fg, Some(palette().muted));
    assert!(!plain_label.add_modifier.contains(Modifier::BOLD));
    let selected_value = style_of(super::form_value("v".into(), true));
    assert_eq!(selected_value.fg, selection_style().fg);
    assert!(selected_value.add_modifier.contains(Modifier::REVERSED));
    assert_eq!(
        style_of(super::form_value("v".into(), false)).fg,
        Some(palette().text)
    );
}
