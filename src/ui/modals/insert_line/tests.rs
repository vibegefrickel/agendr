use crate::{
    app::App,
    ui::{
        test_support::{
            fixed_berlin_app, popup_rows, popup_style_of, press, render_buffer, type_text,
        },
        theme::palette,
    },
};
use crossterm::event::KeyCode;
use ratatui::style::Modifier;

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
async fn the_preview_lists_every_part_of_a_ready_line() {
    let rows = rows_at(
        "14:00 Stand-up @ Room 3 in Kalender personal / Bring notes",
        120,
        40,
    )
    .await;
    assert_eq!(
        rows[..10],
        [
            "",
            " > 14:00 Stand-up @ Room 3 in Kalender personal / Bring notes█",
            "",
            " Date        Wed 14 Jan 2026",
            " Time        14:00 – 15:00",
            " Title       Stand-up",
            " Location    Room 3",
            " Notes       Bring notes",
            " Calendar    Personal",
            "",
        ]
    );
    assert!(rows[10..].iter().all(String::is_empty), "{rows:?}");
}

#[tokio::test]
async fn the_preview_shows_all_day_and_dashes_for_the_missing_parts() {
    let rows = rows_at("Geburtstag Anna", 120, 40).await;
    assert_eq!(
        rows[3..9],
        [
            " Date        Wed 14 Jan 2026",
            " Time        All day",
            " Title       Geburtstag Anna",
            " Location    —",
            " Notes       —",
            " Calendar    Work",
        ]
    );
}

#[tokio::test]
async fn an_incomplete_line_shows_the_preview_and_the_warning_in_the_error_color() {
    let mut app = insert_line_app("23:30").await;
    let buffer = render_buffer(&mut app, 120, 40);
    let rows = popup_rows(&buffer, TITLE);
    assert_eq!(rows[4], " Time        23:30 – 00:30 (next day)");
    assert_eq!(rows[5], " Title       —");
    assert_eq!(rows[9..11], ["", " Add an event title"]);
    assert_eq!(
        popup_style_of(&buffer, TITLE, "Add an event title"),
        (palette().error, Modifier::empty())
    );
    assert_eq!(
        popup_style_of(&buffer, TITLE, "Title"),
        (palette().muted, Modifier::empty())
    );
}

#[tokio::test]
async fn a_line_with_an_invalid_time_shows_only_its_warnings() {
    let buffer = render_buffer(&mut insert_line_app("25:00 Run").await, 120, 40);
    let rows = popup_rows(&buffer, TITLE);
    assert_eq!(
        rows[..5],
        ["", " > 25:00 Run█", "", " “25:00” is not a valid time", ""]
    );
    assert_eq!(
        popup_style_of(&buffer, TITLE, "“25:00”"),
        (palette().error, Modifier::empty())
    );
}

#[tokio::test]
async fn an_unknown_calendar_keeps_the_preview_with_a_dash_for_the_calendar() {
    let rows = rows_at("Plan @ Room in Kalender nowhere", 120, 40).await;
    assert_eq!(
        rows[5..11],
        [
            " Title       Plan",
            " Location    Room",
            " Notes       —",
            " Calendar    —",
            "",
            " Calendar “nowhere” was not found",
        ]
    );
}

#[tokio::test]
async fn a_long_value_takes_one_row() {
    let notes = "bring the slides and the projector and the long cable ".repeat(3);
    let rows = rows_at(&format!("Talk / {notes}"), 80, 24).await;
    let notes_row = rows.iter().find(|row| row.starts_with(" Notes")).unwrap();
    assert!(notes_row.ends_with('…'), "{notes_row}");
    let index = rows.iter().position(|row| row == notes_row).unwrap();
    assert!(rows[index + 1].starts_with(" Calendar    Work"), "{rows:?}");
}

#[tokio::test]
async fn the_popup_grows_so_that_every_warning_stays_visible() {
    let input = format!("25:00 @ in Kalender {} /", "x".repeat(150));
    let rows = rows_at(&input, 80, 24).await;
    let last = rows.iter().rposition(|row| !row.is_empty()).unwrap();
    assert_eq!(rows[last], " Add notes after “/”", "{rows:?}");
    assert!(rows.iter().any(|row| row == " Add a location after “@”"));
}

#[tokio::test]
async fn the_preview_follows_the_12h_time_format() {
    let mut app = insert_line_app("9-10:30 Standup").await;
    app.config.time_format = "12h".into();
    let rows = popup_rows(&render_buffer(&mut app, 120, 40), TITLE);
    assert_eq!(rows[4], " Time        9:00 AM – 10:30 AM");
}

#[tokio::test]
async fn an_80x24_terminal_shows_the_whole_preview() {
    let rows = rows_at("14:00 Stand-up @ Room 3", 80, 24).await;
    assert_eq!(rows.len(), 13, "the popup keeps its 15 rows");
    assert_eq!(rows[8], " Calendar    Work");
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
