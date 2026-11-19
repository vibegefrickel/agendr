use crate::{
    app::App,
    ui::test_support::{fixed_berlin_app, popup_rows, press, render_buffer, type_text},
};
use crossterm::event::KeyCode;

/// The fixture day is Wednesday, 14 January 2026.
const TITLE: &str = " New event on Wednesday, 14 January 2026 ";

/// Opens the insert line with `i` and types `input`, as the user does.
async fn insert_line_app(input: &str) -> App {
    let mut app = fixed_berlin_app(|_| {}).await;
    press(&mut app, KeyCode::Char('i'));
    type_text(&mut app, input);
    app
}

async fn rows_at(input: &str, width: u16, height: u16) -> Vec<String> {
    popup_rows(
        &render_buffer(&mut insert_line_app(input).await, width, height),
        TITLE,
    )
}

#[tokio::test]
async fn the_popup_is_only_the_input_without_a_preview() {
    let rows = rows_at(
        "14:00 Stand-up @ Room 3 in Kalender personal / Bring notes",
        120,
        40,
    )
    .await;
    assert_eq!(
        rows,
        [
            "",
            " > 14:00 Stand-up @ Room 3 in Kalender personal / Bring notes",
            ""
        ]
    );
}

#[tokio::test]
async fn a_line_with_a_problem_shows_no_warning_in_the_popup() {
    let rows = rows_at("25:00 Run", 120, 40).await;
    assert_eq!(rows, ["", " > 25:00 Run", ""]);
}

#[tokio::test]
async fn a_long_input_scrolls_in_one_row_and_the_popup_keeps_its_height() {
    let input = format!("Talk / {}end", "word ".repeat(40));
    let rows = rows_at(&input, 80, 24).await;
    assert_eq!(rows.len(), 3, "{rows:?}");
    assert!(rows[1].starts_with(" > "), "{rows:?}");
    assert!(rows[1].ends_with("word end"), "{rows:?}");
    assert!(rows[0].is_empty() && rows[2].is_empty(), "{rows:?}");
}

#[tokio::test]
async fn a_small_terminal_keeps_the_popup_inside_the_body() {
    let mut app = insert_line_app("14:00 Stand-up").await;
    let buffer = render_buffer(&mut app, 40, 12);
    // The body ends above the 2 footer rows, so the bottom border is on row 9 at the latest.
    let bottom = (0..12)
        .find(|&y| buffer[(4, y)].symbol() == "└")
        .expect("the popup has a bottom border");
    assert!(bottom <= 9, "the bottom border is on row {bottom}");
}
