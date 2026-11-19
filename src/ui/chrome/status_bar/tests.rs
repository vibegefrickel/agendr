use super::*;
use crate::app::{Clock, EventForm, QueryList, VisibleRangeError, VisibleRangeState, Zoom};
use crate::layout::FrameLayout;
use crate::test_time;
use crate::ui::{
    draw,
    test_support::{dense_day_app, fixed_berlin_app, rendered},
};
use jiff::{Timestamp, civil::date};
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer, style::Modifier};

/// Gives a January 2026 instant in Europe/Berlin, the zone of the fixed fixture clock.
fn berlin(day: i8, hour: i8, minute: i8) -> Timestamp {
    test_time::zoned(
        &test_time::berlin(),
        date(2026, 1, day).at(hour, minute, 0, 0),
    )
    .timestamp()
}

/// Builds the app at Wed 14 Jan 2026 10:30 in Berlin with one timed event per title and start.
async fn app_with_events(starts: &[(&str, Timestamp)]) -> App {
    let starts = starts
        .iter()
        .map(|(title, start)| ((*title).to_owned(), *start))
        .collect::<Vec<_>>();
    let mut app = fixed_berlin_app(move |events| {
        let template = events.iter().find(|event| !event.all_day).unwrap().clone();
        *events = starts
            .iter()
            .enumerate()
            .map(|(index, (title, start))| {
                let mut event = template.clone();
                event.id = format!("next-{index}");
                event.title.clone_from(title);
                event.start = *start;
                event.end = *start + SignedDuration::from_hours(1);
                event
            })
            .collect();
    })
    .await;
    for calendar in &mut app.snapshot.calendars {
        calendar.enabled = true;
    }
    let first = app.snapshot.calendars[0].id.clone();
    for event in &mut app.snapshot.events {
        event.calendar_id.clone_from(&first);
    }
    app
}

/// Gives the text of one buffer row.
fn row(buffer: &Buffer, y: u16) -> String {
    (0..buffer.area.width)
        .map(|x| buffer[(x, y)].symbol())
        .collect()
}

/// Draws only the footer into a buffer of `width` columns and one row.
fn footer_buffer(app: &App, width: u16) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, 1)).unwrap();
    terminal
        .draw(|frame| draw_footer(frame, app, frame.area()))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// Gives the text of the left part of the bar.
fn left_text(app: &App) -> String {
    bar_view(app)
        .left
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

/// Gives each text of the middle with its foreground color.
fn middle_of(app: &App) -> Vec<(String, Option<Color>)> {
    bar_view(app)
        .middle
        .into_iter()
        .map(|text| (text.parts.join(" "), text.style.fg))
        .collect()
}

/// Gives the text and the color of the one icon at the right edge.
fn icon_of(app: &App) -> (String, Option<Color>) {
    let icons = bar_view(app).icons;
    assert_eq!(icons.len(), 1);
    (icons[0].content.to_string(), icons[0].style.fg)
}

#[test]
fn every_mode_has_a_vim_like_name_and_a_color_of_its_family() {
    let modes = [
        (Mode::Normal, "NORMAL", Color::Red),
        (Mode::InsertLine, "INSERT", Color::LightGreen),
        (Mode::Search, "SEARCH", Color::Blue),
        (Mode::DateJump, "DATE", Color::Blue),
        (Mode::Palette, "COMMAND", Color::Yellow),
        (Mode::Form, "EDIT", Color::LightCyan),
        (Mode::View, "VIEW", Color::LightCyan),
        (Mode::Help, "HELP", Color::LightCyan),
        (Mode::CalendarManager, "CALENDARS", Color::LightCyan),
        (Mode::CalendarDetails, "CALENDARS", Color::LightCyan),
        (Mode::CalendarCreate, "CALENDARS", Color::LightCyan),
        (Mode::CalendarDeleteConfirm, "CONFIRM", Color::LightRed),
        (Mode::DiscardConfirm, "CONFIRM", Color::LightRed),
        (Mode::Delete, "CONFIRM", Color::LightRed),
        (Mode::RecurringEditScope, "CONFIRM", Color::LightRed),
        (Mode::RecurringDeleteScope, "CONFIRM", Color::LightRed),
    ];
    for (mode, name, color) in modes {
        assert_eq!(mode_name(mode), name, "{mode:?}");
        assert_eq!(mode_color(mode), color, "{mode:?}");
    }
}

#[test]
fn the_mode_view_has_the_name_the_first_letter_and_the_mode_color() {
    let mode = mode_view(Mode::Palette);
    assert_eq!(mode.name, "COMMAND");
    assert_eq!(mode.short_name, "C");
    assert_eq!(mode.color, Color::Yellow);
    let mode = mode_view(Mode::View);
    assert_eq!(
        (mode.name.as_str(), mode.short_name.as_str()),
        ("VIEW", "V")
    );
}

#[tokio::test]
async fn the_bar_draws_the_mode_block_and_one_letter_when_narrow() {
    let app = app_with_events(&[]).await;
    let buffer = footer_buffer(&app, 120);
    assert!(
        row(&buffer, 0).starts_with(" NORMAL "),
        "{:?}",
        row(&buffer, 0)
    );
    let block = &buffer[(1, 0)];
    assert_eq!(block.fg, Color::Red);
    assert_eq!(block.bg, Color::Reset);
    assert!(block.modifier.contains(Modifier::REVERSED | Modifier::BOLD));
    assert!(row(&footer_buffer(&app, 59), 0).starts_with(" N "));
}

#[tokio::test]
async fn the_bar_has_a_ground_across_the_width() {
    let app = app_with_events(&[]).await;
    let buffer = footer_buffer(&app, 120);
    for x in [10, 60, 100] {
        assert_eq!(buffer[(x, 0)].bg, Color::Black, "column {x}");
    }
    assert_eq!(buffer[(60, 0)].fg, Color::Gray);
    assert!(!row(&buffer, 0).contains('─'));
}

#[tokio::test]
async fn a_message_and_a_query_take_the_room_of_the_next_event() {
    let mut app = app_with_events(&[("Architecture review", berlin(14, 13, 0))]).await;
    let next = " NEXT: 13:00 Architecture review ";
    assert_eq!(left_text(&app), next);
    // With the next event, the middle has 22 columns at 80. Without it, the notice fits whole.
    let notice = "Event moved to Thursday 15 January at 14:00";
    app.set_notice(notice);
    assert!(bar_view(&app).left.is_empty());
    let line = row(&footer_buffer(&app, 80), 0);
    assert!(line.contains(&format!(" {notice} ")), "{line:?}");
    // After 8 s, the notice expires and the next event comes back.
    let Clock::Fixed(now) = app.clock.clone() else {
        panic!("the fixture has a fixed clock")
    };
    app.clock = Clock::Fixed(now + SignedDuration::from_secs(8));
    assert!(app.visible_message().is_none());
    assert_eq!(left_text(&app), next);
    let line = row(&footer_buffer(&app, 80), 0);
    assert!(line.contains(next), "{line:?}");
    // An open query also takes the room.
    app.enter_modal(Modal::Search(QueryList {
        query: "review".into(),
        ..QueryList::default()
    }));
    assert!(bar_view(&app).left.is_empty());
    app.close_all_modals();
    assert_eq!(left_text(&app), next);
}

#[tokio::test]
async fn the_next_event_today_shows_its_time_and_title() {
    let mut app = app_with_events(&[
        ("Already started", berlin(14, 10, 0)),
        ("Hidden calendar", berlin(14, 11, 0)),
        ("Treffen mit Horst", berlin(14, 14, 0)),
        ("Later today", berlin(14, 16, 0)),
    ])
    .await;
    let hidden = app.snapshot.calendars[1].id.clone();
    app.snapshot.events[1].calendar_id = hidden;
    app.snapshot.calendars[1].enabled = false;
    assert_eq!(left_text(&app), " NEXT: 14:00 Treffen mit Horst ");
    assert_eq!(bar_view(&app).left[0].style, Style::default());
    let line = row(&footer_buffer(&app, 120), 0);
    assert!(
        line.starts_with(" NORMAL  NEXT: 14:00 Treffen mit Horst "),
        "{line:?}"
    );
}

#[tokio::test]
async fn the_next_event_on_another_day_names_its_weekday() {
    let mut app =
        app_with_events(&[("Holiday", berlin(15, 0, 0)), ("Standup", berlin(16, 9, 0))]).await;
    app.snapshot.events[0].all_day = true;
    assert_eq!(left_text(&app), " NEXT: Fri 09:00 Standup ");
}

#[tokio::test]
async fn the_next_event_is_absent_after_7_days() {
    let app = app_with_events(&[("Far away", berlin(21, 10, 31))]).await;
    assert!(bar_view(&app).left.is_empty());
    let app = app_with_events(&[("Just in time", berlin(21, 10, 30))]).await;
    assert_eq!(left_text(&app), " NEXT: Wed 10:30 Just in time ");
}

#[tokio::test]
async fn the_middle_shows_a_notice_and_an_error_in_their_colors() {
    let mut app = app_with_events(&[]).await;
    assert!(middle_of(&app).is_empty());
    app.set_notice("Saved successfully");
    assert_eq!(
        middle_of(&app),
        [("Saved successfully".to_owned(), Some(palette().text))]
    );
    app.set_error("Permission denied");
    assert_eq!(
        middle_of(&app),
        [("Permission denied".to_owned(), Some(Color::Red))]
    );
    let line = row(&footer_buffer(&app, 120), 0);
    assert!(line.contains(" Permission denied "), "{line:?}");
}

#[tokio::test]
async fn the_middle_echoes_the_typed_query_after_the_status() {
    let mut app = app_with_events(&[]).await;
    app.enter_modal(Modal::Palette(QueryList {
        query: "zoom".into(),
        ..QueryList::default()
    }));
    assert_eq!(middle_of(&app), [(":zoom".to_owned(), None)]);
    app.close_all_modals();
    app.enter_modal(Modal::Search(QueryList {
        query: "re".into(),
        ..QueryList::default()
    }));
    app.set_error("No match");
    assert_eq!(
        middle_of(&app),
        [
            ("/re".to_owned(), None),
            ("No match".to_owned(), Some(Color::Red))
        ]
    );
    let line = row(&footer_buffer(&app, 120), 0);
    assert!(line.starts_with(" SEARCH "), "{line:?}");
    assert!(line.contains(" /re  No match "), "{line:?}");
    app.close_all_modals();
    app.clear_status();
    app.enter_modal(Modal::DateJump("2026-01-20".into()));
    assert_eq!(middle_of(&app), [("2026-01-20".to_owned(), None)]);
}

#[tokio::test]
async fn the_right_groups_hold_the_zoom_and_the_date() {
    let mut app = app_with_events(&[]).await;
    assert_eq!(bar_view(&app).right, ["AGENDA", "Wed 14 Jan"]);
    app.zoom = Zoom::Days(7);
    assert_eq!(bar_view(&app).right, ["7-DAY", "Wed 14 Jan"]);
    let line = row(&footer_buffer(&app, 120), 0);
    assert!(
        line.ends_with(" 7-DAY  Wed 14 Jan  10:30  ✓ Updated now "),
        "{line:?}"
    );
}

#[tokio::test]
async fn the_time_follows_the_time_format() {
    let mut app = app_with_events(&[]).await;
    assert_eq!(bar_view(&app).time, "10:30");
    app.config.time_format = "12h".into();
    assert_eq!(bar_view(&app).time, "10:30 AM");
}

#[tokio::test]
async fn the_sync_icon_is_green_while_all_is_well_and_red_on_a_failure() {
    let mut app = app_with_events(&[]).await;
    assert_eq!(
        icon_of(&app),
        (" ✓ Updated now ".to_owned(), Some(Color::Green))
    );
    app.visible_range_state = VisibleRangeState::Failed(VisibleRangeError {
        request_id: 1,
        range: app.visible_range_request(),
        error: "offline".into(),
        timestamp: Timestamp::now(),
    });
    app.backend.syncing = true;
    assert_eq!(
        icon_of(&app),
        (" RANGE FAILED · R retry ".to_owned(), Some(Color::Red))
    );
    // A sync shows as the sync text, not as the backend state.
    app.visible_range_state = VisibleRangeState::Ready;
    assert_eq!(
        icon_of(&app),
        (" ↻ Syncing… ".to_owned(), Some(Color::Green))
    );
    app.backend.syncing = false;
    app.visible_range_state = VisibleRangeState::Loading;
    assert_eq!(
        icon_of(&app),
        (" LOADING RANGE ".to_owned(), Some(Color::Green))
    );
    // A backend state never shows in the middle.
    assert!(middle_of(&app).is_empty());
}

#[tokio::test]
async fn a_short_bar_keeps_the_mode_the_time_and_the_icon() {
    let app = app_with_events(&[("A long meeting title", berlin(14, 14, 0))]).await;
    let line = row(&footer_buffer(&app, 40), 0);
    assert!(line.starts_with(" N "), "{line:?}");
    assert!(line.ends_with(" 10:30  ✓ Updated now "), "{line:?}");
    for width in [200, 120, 80, 59, 40, 12, 4, 1] {
        assert_eq!(
            row(&footer_buffer(&app, width), 0).chars().count(),
            usize::from(width)
        );
    }
}

#[test]
fn the_footer_is_one_row() {
    let layout = FrameLayout::new(Rect::new(0, 0, 100, 24));
    assert_eq!(layout.footer, Rect::new(0, 23, 100, 1));
}

#[tokio::test]
async fn the_footer_has_no_border_and_clears_an_old_message() {
    let mut app = dense_day_app(1, false).await;
    let form = EventForm::new(
        0,
        &app.snapshot.calendars,
        app.active_date,
        9 * 60,
        60,
        &app.clock,
    );
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    app.set_error("A transient footer message");
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let buffer = terminal.backend().buffer().clone();
    let footer = row(&buffer, 23);
    assert!(footer.starts_with(" NORMAL "), "{footer:?}");
    assert!(footer.contains("A transient footer message"), "{footer:?}");
    assert!(!footer.contains('─'), "{footer:?}");
    app.clear_status();
    app.enter_modal(Modal::Form(Box::new(form)));
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    assert!(!contents.contains("transient footer"), "{contents}");
    assert!(contents.contains(" EDIT "), "{contents}");
}

#[tokio::test]
async fn a_long_search_query_shows_its_end_with_a_leading_ellipsis() {
    let mut app = app_with_events(&[]).await;
    app.enter_modal(Modal::Search(QueryList {
        query: "a very long search query that ends in the-last-word".into(),
        ..QueryList::default()
    }));
    let text = row(&footer_buffer(&app, 60), 0);
    assert!(text.contains("…"), "{text}");
    assert!(text.contains("the-last-word"), "{text}");
    assert!(!text.contains("a very long"), "{text}");
}
