use super::*;
use crate::app::QueryList;
use crate::ui::{
    draw_view, sync_timeline_viewport,
    test_support::{dense_day_app, fixed_berlin_app, press, type_text},
};
use crossterm::event::KeyCode;
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer, layout::Position, style::Color};

/// Draws `app` at `width` x 40 as the event loop does, and gives the buffer and the cursor.
fn render(app: &mut App, width: u16) -> (Buffer, Position) {
    let (_, view) = sync_timeline_viewport(app, Rect::new(0, 0, width, 40));
    let mut terminal = Terminal::new(TestBackend::new(width, 40)).unwrap();
    terminal.draw(|frame| draw_view(frame, app, &view)).unwrap();
    let cursor = terminal.get_cursor_position().unwrap();
    (terminal.backend().buffer().clone(), cursor)
}

/// Gives the short day of the active date, the right text of the insert line.
fn active_day(app: &App) -> String {
    bar_date(&start_of_day(&app.clock.zone(), app.active_date).unwrap())
}

/// Gives the text of one buffer row.
fn row(buffer: &Buffer, y: u16) -> String {
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}

/// Gives the text of the omnibox row and the bar row of a 40-row frame.
fn omnibox_and_bar(app: &mut App) -> (String, String) {
    let (buffer, _) = render(app, 120);
    (row(&buffer, 39), row(&buffer, 38))
}

#[tokio::test]
async fn a_question_takes_the_omnibox_row_and_the_bar_stays_above_it() {
    let mut app = dense_day_app(1, false).await;
    app.enter_modal(Modal::DiscardConfirm);
    let (omnibox, bar) = omnibox_and_bar(&mut app);
    assert_eq!(
        omnibox.trim_end(),
        "unsaved changes  y save  n discard  esc keep editing"
    );
    assert!(bar.starts_with(" CONFIRM "), "{bar:?}");
}

#[tokio::test]
async fn each_typed_line_shows_its_prompt_and_puts_the_cursor_after_the_text() {
    let mut app = dense_day_app(2, false).await;
    let day = active_day(&app);
    let cases = [
        (
            Modal::InsertLine("Lunch 12:00".into()),
            "+Lunch 12:00",
            day.as_str(),
            12,
        ),
        (
            Modal::DateJump("2026-01-20".into()),
            "Go to date: 2026-01-20",
            "YYYY-MM-DD · DD.MM.YYYY · today · tomorrow",
            22,
        ),
        (
            Modal::Search(QueryList {
                query: "dense".into(),
                ..QueryList::default()
            }),
            "/dense",
            "2 results",
            6,
        ),
        (
            Modal::Palette(QueryList {
                query: "zoom".into(),
                ..QueryList::default()
            }),
            ":zoom",
            "",
            5,
        ),
    ];
    for (modal, line, right, column) in cases {
        app.close_all_modals();
        app.enter_modal(modal);
        app.refresh_search_results();
        let (buffer, cursor) = render(&mut app, 120);
        let omnibox = row(&buffer, 39);
        assert!(omnibox.starts_with(&format!("{line} ")), "{omnibox:?}");
        // The right text ends before the column of right padding.
        assert!(
            omnibox.trim_end().ends_with(right) && omnibox.ends_with(' '),
            "{omnibox:?}"
        );
        assert_eq!(cursor, Position::new(column, 39), "{line}");
    }
}

#[tokio::test]
async fn the_insert_line_types_into_the_omnibox_and_draws_no_popup() {
    let mut app = fixed_berlin_app(|_| {}).await;
    press(&mut app, KeyCode::Char('i'));
    type_text(&mut app, "14:00 Stand-up");
    let (buffer, cursor) = render(&mut app, 120);
    let omnibox = row(&buffer, 39);
    assert!(omnibox.starts_with("+14:00 Stand-up "), "{omnibox:?}");
    // The right text names the day of the new event, as the title of the old popup did.
    assert!(omnibox.trim_end().ends_with(" Wed 14 Jan"), "{omnibox:?}");
    assert_eq!(cursor, Position::new(15, 39));
    assert!(row(&buffer, 38).starts_with(" INSERT "));
    let rows = crate::ui::test_support::buffer_rows(&buffer);
    assert!(
        !rows.iter().any(|text| text.contains("New event on")),
        "{rows:#?}"
    );
}

#[tokio::test]
async fn a_right_text_gives_way_on_a_narrow_row_and_the_date_and_the_cursor_show() {
    let mut app = dense_day_app(1, false).await;
    let day = active_day(&app);
    for width in [40, 50, 60] {
        app.close_all_modals();
        app.enter_modal(Modal::DateJump("2026-01-20".into()));
        let (buffer, cursor) = render(&mut app, width);
        let omnibox = row(&buffer, 39);
        // The formats leave fewer than 12 columns for the date, so they give way.
        assert_eq!(omnibox.trim_end(), "Go to date: 2026-01-20", "{width}");
        assert_eq!(cursor, Position::new(22, 39), "{width}");
        // The short day of the insert line leaves room for the text, so it stays.
        app.close_all_modals();
        app.enter_modal(Modal::InsertLine("Lunch".into()));
        let (buffer, cursor) = render(&mut app, width);
        let omnibox = row(&buffer, 39);
        assert!(omnibox.starts_with("+Lunch "), "{width}: {omnibox:?}");
        assert!(omnibox.trim_end().ends_with(&day), "{width}: {omnibox:?}");
        assert_eq!(cursor, Position::new(6, 39), "{width}");
    }
}

#[tokio::test]
async fn the_formats_of_the_date_jump_stay_while_the_date_keeps_12_columns() {
    let mut app = dense_day_app(1, false).await;
    app.enter_modal(Modal::DateJump("2026-01-20".into()));
    // 67 columns: 66 without the padding, 43 for the formats and the gap, 12 for the prompt,
    // and 11 for the date.
    let (buffer, _) = render(&mut app, 67);
    assert_eq!(row(&buffer, 39).trim_end(), "Go to date: 2026-01-20");
    let (buffer, cursor) = render(&mut app, 68);
    let omnibox = row(&buffer, 39);
    assert!(
        omnibox.trim_end().ends_with(DATE_JUMP_FORMATS),
        "{omnibox:?}"
    );
    assert_eq!(cursor, Position::new(22, 39));
    assert_eq!(omnibox_input_width(&app, Rect::new(0, 39, 68, 1)), Some(12));
}

#[tokio::test]
async fn a_long_typed_line_keeps_its_end_and_the_cursor_inside_the_row() {
    let mut app = dense_day_app(1, false).await;
    let query = format!("{}the-last-word", "a long search query ".repeat(4));
    app.enter_modal(Modal::Search(QueryList {
        query: query.as_str().into(),
        ..QueryList::default()
    }));
    app.refresh_search_results();
    let (buffer, cursor) = render(&mut app, 60);
    let omnibox = row(&buffer, 39);
    assert!(omnibox.starts_with('/'), "{omnibox:?}");
    assert!(omnibox.contains("the-last-word"), "{omnibox:?}");
    assert!(omnibox.trim_end().ends_with("0 results"), "{omnibox:?}");
    // The field ends one column before the gap in front of `0 results`.
    let right_start = u16::try_from(60 - 1 - "0 results".len()).unwrap();
    assert_eq!(cursor.y, 39);
    assert!(cursor.x < right_start - 1, "{cursor:?}");
    assert_eq!(buffer[(cursor.x - 1, 39)].symbol(), "d");
}

#[tokio::test]
async fn a_notice_shows_in_gray_and_an_error_in_red() {
    let mut app = dense_day_app(1, false).await;
    app.set_notice("Event saved");
    let (buffer, _) = render(&mut app, 120);
    assert_eq!(row(&buffer, 39).trim_end(), "Event saved");
    assert_eq!(buffer[(0, 39)].fg, Color::Gray);
    assert!(!row(&buffer, 38).contains("Event saved"));
    app.set_error("Permission denied");
    let (buffer, _) = render(&mut app, 120);
    assert_eq!(row(&buffer, 39).trim_end(), "Permission denied");
    assert_eq!(buffer[(0, 39)].fg, Color::Red);
}

#[tokio::test]
async fn the_omnibox_row_is_empty_without_a_question_a_line_or_a_message() {
    let mut app = dense_day_app(1, false).await;
    let (omnibox, bar) = omnibox_and_bar(&mut app);
    assert!(omnibox.trim().is_empty(), "{omnibox:?}");
    assert!(bar.starts_with(" NORMAL "), "{bar:?}");
}

#[tokio::test]
async fn a_question_comes_before_a_typed_line_and_a_typed_line_before_a_message() {
    let mut app = dense_day_app(1, false).await;
    app.set_notice("Event saved");
    app.enter_modal(Modal::InsertLine("Lunch".into()));
    app.enter_modal(Modal::DiscardConfirm);
    let (omnibox, _) = omnibox_and_bar(&mut app);
    assert!(omnibox.starts_with("unsaved changes"), "{omnibox:?}");
    app.close_all_modals();
    app.enter_modal(Modal::InsertLine("Lunch".into()));
    let (omnibox, _) = omnibox_and_bar(&mut app);
    assert!(omnibox.starts_with("+Lunch "), "{omnibox:?}");
    app.close_all_modals();
    let (omnibox, _) = omnibox_and_bar(&mut app);
    assert_eq!(omnibox.trim_end(), "Event saved");
}

#[tokio::test]
async fn the_view_picks_the_first_of_the_question_the_line_and_the_message() {
    let mut app = dense_day_app(1, false).await;
    app.enter_modal(Modal::DiscardConfirm);
    let question = app.question().unwrap();
    let field = TextField::from("Lunch");
    let line = TypedLine {
        prompt: INSERT_LINE_PROMPT,
        field: &field,
        right: None,
    };
    let notice = Some(VisibleStatus::Notice("Event saved"));
    assert!(matches!(
        omnibox_view(Some(&question), Some(&line), notice),
        Some(OmniboxView::Question(_))
    ));
    assert!(matches!(
        omnibox_view(None, Some(&line), notice),
        Some(OmniboxView::Typed { cursor: true, .. })
    ));
    assert!(matches!(
        omnibox_view(None, None, notice),
        Some(OmniboxView::Status {
            text: "Event saved",
            tone: Tone::Note,
            keep_end: false
        })
    ));
    assert!(matches!(
        omnibox_view(None, None, Some(VisibleStatus::Error("No match"))),
        Some(OmniboxView::Status {
            tone: Tone::Alert,
            ..
        })
    ));
    assert!(omnibox_view(None, None, None).is_none());
}
