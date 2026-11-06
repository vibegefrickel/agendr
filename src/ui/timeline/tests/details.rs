use super::events::{LabelFlow, LabelRow};
use super::*;
use crate::layout::TimelineRun;
use crate::ui::test_support::{find_in_buffer, fixed_berlin_app, render_buffer};

/// Builds the app of the fixture day with only the stand-up, changed by `change`.
async fn standup_app(change: impl FnOnce(&mut Event)) -> App {
    fixed_berlin_app(|events| {
        events.retain(|event| event.title == "Team stand-up");
        let standup = &mut events[0];
        standup.location = "Augustusplatz 1\nLeipzig".into();
        standup.notes = "Bring the card\n\n  and a pen ".into();
        change(standup);
    })
    .await
}

/// Gives a run of the stand-up: a box of `width` x `height` between the edges.
#[expect(
    clippy::default_trait_access,
    reason = "the layout module does not export the clip type"
)]
fn run(width: u16, height: u16, labeled: bool) -> TimelineRun {
    TimelineRun {
        event_index: 0,
        rect: Rect::new(0, 0, width + 2, height),
        is_long: false,
        clipped: Default::default(),
        labeled,
    }
}

/// Gives the label rows of the stand-up in one box of `width` x `height` between the edges.
fn rows(app: &App, width: u16, height: u16, selected: bool) -> Vec<LabelRow> {
    let run = run(width, height, true);
    LabelFlow::new(app, &app.snapshot.events[0], true).rows(&run, selected, box_inner(run.rect))
}

/// Joins the parts of each row, as the screen shows them.
fn joined(rows: Vec<LabelRow>) -> Vec<String> {
    rows.into_iter()
        .map(|row| format!("{}{}", row.bold, row.plain))
        .collect()
}

/// Gives the texts of the label rows in a box 20 columns wide, as the screen shows them.
fn texts(app: &App, height: u16, selected: bool) -> Vec<String> {
    joined(rows(app, 20, height, selected))
}

#[tokio::test]
async fn the_next_run_of_a_split_box_goes_on_with_the_label() {
    let app = standup_app(|_| {}).await;
    let mut flow = LabelFlow::new(&app, &app.snapshot.events[0], true);
    // A narrow first run of one row holds only the title.
    let first = run(13, 1, true);
    assert_eq!(
        joined(flow.rows(&first, false, box_inner(first.rect))),
        ["Team stand-up"]
    );
    let second = run(30, 3, false);
    assert_eq!(
        joined(flow.rows(&second, false, box_inner(second.rect))),
        ["09:00–09:30", "Augustusplatz 1", "Leipzig"]
    );
    let third = run(30, 5, false);
    assert_eq!(
        joined(flow.rows(&third, false, box_inner(third.rect))),
        ["Bring the card", "and a pen"]
    );
    // Nothing is left for a fourth run.
    assert!(flow.rows(&third, false, box_inner(third.rect)).is_empty());
}

#[tokio::test]
async fn a_tall_box_shows_the_times_after_the_title_and_then_the_details() {
    let app = standup_app(|_| {}).await;
    assert_eq!(
        texts(&app, 10, false),
        [
            "Team stand-up",
            "09:00–09:30",
            "Augustusplatz 1",
            "Leipzig",
            "Bring the card",
            "and a pen",
        ]
    );
    // The details take only the rows that are free.
    assert_eq!(
        texts(&app, 4, true),
        [
            "▶ Team stand-up",
            "09:00–09:30",
            "Augustusplatz 1",
            "Leipzig"
        ]
    );
}

#[tokio::test]
async fn only_the_title_is_bold_and_the_times_share_its_row_when_they_fit() {
    let app = standup_app(|_| {}).await;
    let wide = rows(&app, 40, 2, false);
    assert_eq!(
        wide[0],
        LabelRow {
            bold: "Team stand-up".into(),
            plain: " 09:00–09:30".into(),
        }
    );
    assert_eq!(
        (wide[1].bold.as_str(), wide[1].plain.as_str()),
        ("", "Augustusplatz 1")
    );
    let narrow = rows(&app, 20, 2, false);
    assert_eq!(
        (narrow[0].bold.as_str(), narrow[0].plain.as_str()),
        ("Team stand-up", "")
    );
    assert_eq!(
        (narrow[1].bold.as_str(), narrow[1].plain.as_str()),
        ("", "09:00–09:30")
    );
}

#[tokio::test]
async fn a_short_box_shows_the_title_and_the_times_only() {
    let app = standup_app(|_| {}).await;
    assert_eq!(texts(&app, 2, false), ["Team stand-up", "09:00–09:30"]);
    // One row keeps the title and drops the times that do not fit.
    assert_eq!(texts(&app, 1, false), ["Team stand-up"]);
    // A long title takes the rows of the details.
    let app =
        standup_app(|standup| standup.title = "Team stand-up with the whole group".into()).await;
    assert_eq!(
        texts(&app, 3, false),
        ["Team stand-up with", "the whole group", "09:00–09:30"]
    );
}

/// Draws the Day level of the stand-up from 09:00 to 12:00 in a 120 x 40 terminal.
async fn draw_standup() -> ratatui::buffer::Buffer {
    let mut app = standup_app(|standup| standup.end = standup.start + Duration::hours(3)).await;
    app.zoom = Zoom::Days(1);
    app.selected_event = usize::MAX;
    render_buffer(&mut app, 120, 40)
}

#[tokio::test]
async fn the_screen_shows_the_title_in_bold_and_the_times_and_details_plain() {
    let buffer = draw_standup().await;
    let find = |needle: &str| {
        let (x, y) = find_in_buffer(&buffer, needle).unwrap_or_else(|| panic!("{needle} is drawn"));
        (y, buffer[(x, y)].modifier.contains(Modifier::BOLD))
    };
    let (title_y, title_bold) = find("Team stand-up 09:00–12:00");
    assert!(title_bold);
    assert_eq!(find("09:00–12:00"), (title_y, false));
    // The details follow on the next row, without a blank row.
    assert_eq!(find("Augustusplatz 1"), (title_y + 1, false));
}

#[tokio::test]
async fn the_wide_part_of_an_overlapped_box_shows_the_details() {
    // A one-hour event at the start of the stand-up splits its box into a narrow part and a wide
    // part below it.
    let mut app = fixed_berlin_app(|events| {
        events.retain(|event| event.title == "Team stand-up");
        let mut overlap = events[0].clone();
        overlap.id = "overlap".into();
        overlap.title = "Overlap".into();
        overlap.end = overlap.start + Duration::hours(1);
        let standup = &mut events[0];
        standup.end = standup.start + Duration::hours(3);
        standup.location = "Augustusplatz 1\nLeipzig".into();
        events.push(overlap);
    })
    .await;
    app.zoom = Zoom::Days(1);
    app.selected_event = usize::MAX;
    let buffer = render_buffer(&mut app, 120, 40);
    let (title_x, title_y) = find_in_buffer(&buffer, "Team stand-up").expect("the title is drawn");
    let (detail_x, detail_y) =
        find_in_buffer(&buffer, "Leipzig").expect("the wide part shows the details");
    assert!(detail_y > title_y + 1, "the details sit in the wide part");
    assert!(detail_x <= title_x);
}
