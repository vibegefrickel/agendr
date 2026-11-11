use super::*;
use crate::app::{EventForm, QueryList, VisibleRangeError, VisibleRangeState, Zoom};
use crate::ui::{
    draw,
    test_support::{FIXTURE_DAY, dense_day_app, fixed_berlin_app, rendered},
};
use chrono::{DateTime, TimeZone as _};
use chrono_tz::Europe::Berlin;
use ratatui::{Terminal, backend::TestBackend, buffer::Buffer};

/// Gives a January 2026 instant in Europe/Berlin, the zone of the fixed fixture clock.
fn berlin(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
    Berlin
        .with_ymd_and_hms(2026, 1, day, hour, minute, 0)
        .single()
        .unwrap()
        .to_utc()
}

/// Builds the app at Wed 14 Jan 2026 10:30 in Berlin with one timed event per title and start.
async fn app_with_events(starts: &[(&str, DateTime<Utc>)]) -> App {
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
                event.end = *start + Duration::hours(1);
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

/// Draws only the footer into a buffer of `width` columns and 2 rows.
fn footer_buffer(app: &App, width: u16) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(width, 2)).unwrap();
    terminal
        .draw(|frame| draw_footer(frame, app, frame.area()))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The right edge of the fixture at 10:30 with a cache from now.
const RIGHT_EDGE: &str = " Wed 14 Jan 10:30 · ✓ Updated now ";

#[test]
fn every_mode_has_a_vim_like_name_and_a_color_of_its_family() {
    let modes = [
        (Mode::Normal, "NORMAL", Color::Red),
        (Mode::InsertLine, "INSERT", Color::LightGreen),
        (Mode::Search, "SEARCH", Color::Blue),
        (Mode::DateJump, "DATE", Color::Blue),
        (Mode::Palette, "COMMAND", Color::Yellow),
        (Mode::Details, "DETAILS", Color::LightCyan),
        (Mode::Form, "EDIT", Color::LightCyan),
        (Mode::Help, "HELP", Color::LightCyan),
        (Mode::Calendars, "CALENDARS", Color::LightCyan),
        (Mode::CalendarManager, "CALENDARS", Color::LightCyan),
        (Mode::CalendarManagerDetails, "CALENDARS", Color::LightCyan),
        (Mode::CalendarCreate, "CALENDARS", Color::LightCyan),
        (Mode::CalendarRename, "CALENDARS", Color::LightCyan),
        (Mode::CalendarColor, "CALENDARS", Color::LightCyan),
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
fn the_mode_block_reverses_the_mode_color_and_shows_one_letter_when_narrow() {
    let block = mode_block(Mode::Normal, 60);
    assert_eq!(block.content, " NORMAL ");
    assert_eq!(block.style.fg, Some(Color::Red));
    assert_eq!(block.style.bg, Some(Color::Reset));
    assert!(
        block
            .style
            .add_modifier
            .contains(Modifier::REVERSED | Modifier::BOLD)
    );
    assert_eq!(mode_block(Mode::Normal, 59).content, " N ");
    assert_eq!(mode_block(Mode::Palette, 40).content, " C ");
}

#[tokio::test]
async fn the_bar_holds_the_mode_and_at_the_right_edge_the_zoom_the_time_and_the_sync_text() {
    let mut app = app_with_events(&[]).await;
    let line = status_bar(&app, 120).to_string();
    assert!(line.starts_with(" NORMAL   "), "{line:?}");
    assert!(
        line.ends_with(&format!(" AGENDA ·{RIGHT_EDGE}")),
        "{line:?}"
    );
    assert!(!line.contains("sel "), "{line:?}");
    assert_eq!(display_width(&line), 120);
    let bar = status_bar(&app, 120);
    let last = bar.spans.last().unwrap();
    assert_eq!(last.style.fg, Some(Color::White));

    app.zoom = Zoom::Days(7);
    app.config.time_format = "12h".into();
    let line = status_bar(&app, 120).to_string();
    assert!(line.contains(" 7-DAY · Wed 14 Jan 10:30 AM · "), "{line:?}");
}

#[tokio::test]
async fn the_bar_has_a_ground_across_the_width_and_the_message_line_has_none() {
    let mut app = app_with_events(&[]).await;
    app.set_notice("Saved");
    let buffer = footer_buffer(&app, 120);
    for x in [10, 60, 119] {
        assert_eq!(buffer[(x, 0)].bg, Color::Black, "column {x}");
    }
    assert_eq!(buffer[(60, 0)].fg, Color::Gray);
    assert_eq!(buffer[(0, 0)].bg, Color::Reset);
    assert_eq!(buffer[(0, 1)].bg, Color::Reset);
    assert_eq!(buffer[(60, 1)].bg, Color::Reset);
    assert_eq!(row(&buffer, 1).trim_end(), "Saved");
    assert!(!row(&buffer, 0).contains('─'));
}

#[tokio::test]
async fn the_selected_day_shows_only_when_it_is_not_today_and_names_another_year() {
    let mut app = app_with_events(&[]).await;
    app.active_date = FIXTURE_DAY + Duration::days(2);
    let line = status_bar(&app, 120).to_string();
    assert!(line.starts_with(" NORMAL  sel Fri 16 Jan "), "{line:?}");
    app.active_date = FIXTURE_DAY + Duration::days(365);
    let line = status_bar(&app, 120).to_string();
    assert!(
        line.starts_with(" NORMAL  sel Thu 14 Jan 2027 "),
        "{line:?}"
    );
    // The today group at the right edge stays without the year.
    assert!(line.ends_with(RIGHT_EDGE), "{line:?}");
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
    let line = status_bar(&app, 120).to_string();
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
    let line = status_bar(&app, 120).to_string();
    assert!(line.contains(" NEXT: Fri 09:00 Standup "), "{line:?}");
}

#[tokio::test]
async fn the_next_event_is_absent_after_7_days() {
    let app = app_with_events(&[("Far away", berlin(21, 10, 31))]).await;
    let line = status_bar(&app, 120).to_string();
    assert!(!line.contains("NEXT"), "{line:?}");
    let app = app_with_events(&[("Just in time", berlin(21, 10, 30))]).await;
    let line = status_bar(&app, 120).to_string();
    assert!(line.contains("NEXT: Wed 10:30 Just in time"), "{line:?}");
}

#[tokio::test]
async fn a_short_bar_drops_the_sync_text_then_the_last_middle_groups_and_keeps_the_zoom() {
    let mut app = app_with_events(&[("A long meeting title", berlin(14, 14, 0))]).await;
    app.active_date = FIXTURE_DAY + Duration::days(2);
    let middle = " sel Fri 16 Jan · NEXT: 14:00 A long meeting title ";
    let right = " AGENDA · Wed 14 Jan 10:30 ";
    // The block, the whole middle, the zoom and the time fit, but not the sync text.
    let width = 8 + display_width(middle) + display_width(right);
    let line = status_bar(&app, u16::try_from(width).unwrap()).to_string();
    assert_eq!(line, format!(" NORMAL {middle}{right}"));

    // Five columns less drop the next event as a whole.
    let line = status_bar(&app, u16::try_from(width - 5).unwrap()).to_string();
    assert!(line.starts_with(" NORMAL  sel Fri 16 Jan  "), "{line:?}");
    assert!(!line.contains("NEXT"), "{line:?}");
    assert!(line.ends_with(right), "{line:?}");

    // Below 60 columns, the block shows one letter, and only the zoom and the time stay.
    let line = status_bar(&app, 30).to_string();
    assert_eq!(line, format!(" N {right}"));

    // At last, the time goes, and the zoom stays.
    let line = status_bar(&app, 20).to_string();
    assert_eq!(line, " N  sel Fr…  AGENDA ");

    for width in [200, 160, 120, 100, 80, 59, 40, 12, 4, 0] {
        let line = status_bar(&app, width).to_string();
        assert!(
            display_width(&line) <= usize::from(width),
            "{width}: {line:?}"
        );
    }
}

#[tokio::test]
async fn a_backend_state_replaces_the_sync_text_and_never_shows_on_the_message_line() {
    let mut app = app_with_events(&[]).await;
    app.visible_range_state = VisibleRangeState::Failed(VisibleRangeError {
        request_id: 1,
        range: app.visible_range_request(),
        error: "offline".into(),
        timestamp: Utc::now(),
    });
    app.backend.syncing = true;
    let bar = status_bar(&app, 120);
    assert!(
        bar.to_string()
            .ends_with(" Wed 14 Jan 10:30 · RANGE FAILED · R retry "),
        "{bar}"
    );
    let state = bar
        .spans
        .iter()
        .find(|span| span.content == "RANGE FAILED · R retry")
        .unwrap();
    assert_eq!(state.style.fg, Some(Color::Red));
    assert_eq!(message_line(&app, 120).to_string(), "");

    // A sync shows as the sync text, not as the backend state.
    app.visible_range_state = VisibleRangeState::Ready;
    let line = status_bar(&app, 120).to_string();
    assert!(line.ends_with(" · ↻ Syncing… "), "{line:?}");
    assert!(!line.contains("SYNCING"), "{line:?}");

    app.backend.syncing = false;
    app.visible_range_state = VisibleRangeState::Loading;
    let bar = status_bar(&app, 120);
    assert!(bar.to_string().ends_with(" · LOADING RANGE "), "{bar}");
    assert_eq!(bar.spans.last().unwrap().style.fg, Some(Color::White));
    app.set_notice("Event created");
    assert_eq!(message_line(&app, 120).to_string(), "Event created");
}

#[tokio::test]
async fn the_message_line_shows_an_error_and_a_notice_in_their_colors() {
    let mut app = app_with_events(&[]).await;
    assert_eq!(message_line(&app, 80).to_string(), "");
    app.set_notice("Saved successfully");
    let notice = message_line(&app, 80);
    assert_eq!(notice.to_string(), "Saved successfully");
    assert_eq!(notice.spans[0].style.fg, Some(palette().text));
    app.set_error("Permission denied");
    let error = message_line(&app, 80);
    assert_eq!(error.to_string(), "Permission denied");
    assert_eq!(error.spans[0].style.fg, Some(Color::Red));
    assert_eq!(message_line(&app, 10).to_string(), "Permissio…");
    // The message line shows the status, so the bar does not.
    assert!(!status_bar(&app, 120).to_string().contains("Permission"));
}

#[tokio::test]
async fn the_message_line_echoes_the_typed_query_after_the_prompt() {
    let mut app = app_with_events(&[]).await;
    app.enter_modal(Modal::Palette(QueryList {
        query: "zoom".into(),
        ..QueryList::default()
    }));
    let palette_line = message_line(&app, 80);
    assert_eq!(palette_line.to_string(), "❯ :zoom");
    assert_eq!(palette_line.spans[0].style.fg, Some(palette().text));
    app.close_all_modals();
    app.enter_modal(Modal::Search(QueryList {
        query: "a very long search query".into(),
        ..QueryList::default()
    }));
    assert_eq!(
        message_line(&app, 80).to_string(),
        "❯ /a very long search query"
    );
    assert_eq!(message_line(&app, 10).to_string(), "❯ /… query");
    app.close_all_modals();
    app.enter_modal(Modal::DateJump("2026-01-20".into()));
    assert_eq!(message_line(&app, 80).to_string(), "❯ 2026-01-20");
}

#[tokio::test]
async fn the_status_moves_into_the_bar_while_the_message_line_shows_a_query() {
    let mut app = app_with_events(&[]).await;
    app.enter_modal(Modal::Search(QueryList {
        query: "re".into(),
        ..QueryList::default()
    }));
    app.set_error("No match");
    assert_eq!(message_line(&app, 80).to_string(), "❯ /re");
    let bar = status_bar(&app, 120);
    assert!(bar.to_string().starts_with(" SEARCH  No match "), "{bar}");
    let error = bar
        .spans
        .iter()
        .find(|span| span.content == "No match")
        .unwrap();
    assert_eq!(error.style.fg, Some(Color::Red));
    app.set_notice("Copied");
    let bar = status_bar(&app, 120);
    let notice = bar
        .spans
        .iter()
        .find(|span| span.content == "Copied")
        .unwrap();
    assert_eq!(notice.style.fg, None);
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
        app.clock,
    );
    let mut terminal = Terminal::new(TestBackend::new(100, 24)).unwrap();
    app.set_error("A deliberately long transient footer message");
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let buffer = terminal.backend().buffer().clone();
    assert!(
        row(&buffer, 22).starts_with(" NORMAL "),
        "{:?}",
        row(&buffer, 22)
    );
    assert!(!row(&buffer, 22).contains('─'), "{:?}", row(&buffer, 22));
    assert!(
        row(&buffer, 23).starts_with("A deliberately long"),
        "{:?}",
        row(&buffer, 23)
    );
    app.clear_status();
    app.enter_modal(Modal::Form(Box::new(form)));
    terminal.draw(|frame| draw(frame, &app)).unwrap();
    let contents = rendered(&terminal);
    assert!(!contents.contains("deliberately long"), "{contents}");
    assert!(contents.contains(" EDIT "), "{contents}");
}

#[test]
fn the_groups_stop_before_a_separator_that_has_no_room() {
    let base = Style::default();
    let groups: Vec<Group> = vec![("ab".into(), base), ("cd".into(), base)];
    let text = |room: usize| {
        group_spans(&groups, room, base)
            .iter()
            .map(|span| span.content.as_ref())
            .collect::<String>()
    };
    // Six columns: the two spaces and "ab" leave two, less than the three of the separator.
    assert_eq!(text(6), " ab ");
    // Eight columns: the separator fits, and "cd" fills the last column with an ellipsis.
    assert_eq!(text(8), " ab · … ");
    assert_eq!(text(9), " ab · cd ");
}
