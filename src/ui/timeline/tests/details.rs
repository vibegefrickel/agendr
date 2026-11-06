use super::events::{RunLabel, run_label_lines};
use super::*;
use crate::layout::TimelineRun;
use crate::ui::test_support::{fixed_berlin_app, render_buffer};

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

/// Gives the label of the stand-up in a box of `height` rows, 20 columns between the edges.
#[expect(
    clippy::default_trait_access,
    reason = "the layout module does not export the clip type"
)]
fn label(app: &App, height: u16, selected: bool) -> RunLabel {
    let run = TimelineRun {
        event_index: 0,
        rect: Rect::new(0, 0, 22, height),
        is_long: false,
        clipped: Default::default(),
        labeled: true,
    };
    run_label_lines(
        app,
        &app.snapshot.events[0],
        &run,
        selected,
        box_inner(run.rect),
    )
}

#[tokio::test]
async fn a_tall_box_shows_the_details_after_a_blank_row() {
    let app = standup_app(|_| {}).await;
    let tall = label(&app, 10, false);
    assert_eq!(
        tall.lines,
        [
            "Team stand-up",
            "",
            "09:00–09:30",
            "Augustusplatz 1",
            "Leipzig",
            "Bring the card",
            "and a pen",
        ]
    );
    assert_eq!(tall.title_rows, 1);
    // The details take only the rows that are free.
    assert_eq!(
        label(&app, 4, true).lines,
        ["▶ Team stand-up", "", "09:00–09:30", "Augustusplatz 1"]
    );
}

#[tokio::test]
async fn a_box_without_room_for_a_blank_row_and_a_detail_shows_only_the_title() {
    let app = standup_app(|_| {}).await;
    assert_eq!(label(&app, 2, false).lines, ["Team stand-up"]);
    // A title of two rows leaves no room in three rows.
    let app =
        standup_app(|standup| standup.title = "Team stand-up with the whole group".into()).await;
    let short = label(&app, 3, false);
    assert_eq!(short.lines, ["Team stand-up with", "the whole group"]);
    assert_eq!(short.title_rows, 2);
}

#[tokio::test]
async fn the_title_is_bold_and_the_details_are_not() {
    let mut app = standup_app(|standup| {
        standup.end = standup.start + Duration::hours(3);
    })
    .await;
    app.zoom = Zoom::Days(1);
    app.selected_event = usize::MAX;
    let buffer = render_buffer(&mut app, 120, 40);
    let find = |needle: &str| {
        (0..buffer.area.height)
            .find_map(|y| {
                let row = row_text(&buffer, Rect::new(0, y, buffer.area.width, 1));
                row.contains(needle).then(|| {
                    let before = row.split(needle).next().unwrap_or_default();
                    let x = u16::try_from(before.chars().count()).unwrap();
                    buffer[(x, y)].modifier
                })
            })
            .unwrap_or_else(|| panic!("{needle} is drawn"))
    };
    assert!(find("Team stand-up").contains(Modifier::BOLD));
    assert!(!find("09:00–12:00").contains(Modifier::BOLD));
    assert!(!find("Leipzig").contains(Modifier::BOLD));
}
