use super::events::today_now_text;
use super::*;
use crate::hit_test::TimelineHitGeometry;
use crate::ui::test_support::{FIXTURE_DAY, fixed_berlin_app, render_buffer};
use ratatui::buffer::Buffer;

/// Draws a seven-day grid at 10:30 on `FIXTURE_DAY` with `active_date` selected. `change` edits
/// the seeded events first.
async fn week(
    active_date: NaiveDate,
    change: impl FnOnce(&mut Vec<Event>),
) -> (Buffer, TimelineHitGeometry) {
    let mut app = fixed_berlin_app(change).await;
    app.zoom = Zoom::Days(7);
    app.active_date = active_date;
    let buffer = render_buffer(&mut app, 120, 40);
    let Some(CalendarHitGeometry::Week(geometry)) =
        calendar_hit_geometry(&app, Rect::new(0, 0, 120, 40))
    else {
        panic!("week geometry must be available");
    };
    (buffer, geometry)
}

/// Draws a seven-day grid without events.
async fn empty_week(active_date: NaiveDate) -> (Buffer, TimelineHitGeometry) {
    week(active_date, Vec::clear).await
}

/// Gives the index of the today column.
fn today_index(geometry: &TimelineHitGeometry) -> usize {
    geometry
        .day_columns
        .iter()
        .position(|column| column.date == FIXTURE_DAY)
        .expect("the week shows today")
}

/// Gives the rows of the timed grid. They fill the bottom of the timed area, below the header
/// and the all-day lanes.
fn timed_rows(geometry: &TimelineHitGeometry) -> std::ops::Range<u16> {
    let bottom = geometry.timed_area.y + geometry.timed_area.height;
    bottom - geometry.viewport.rows..bottom
}

/// Gives the timed row of one day column at `y`.
fn day_row(geometry: &TimelineHitGeometry, index: usize, y: u16) -> Rect {
    let column = geometry.day_columns[index].rect;
    Rect::new(column.x, y, column.width, 1)
}

/// Gives the row of the today now line: the row of the today column that holds `NOW`.
fn now_y(buffer: &Buffer, geometry: &TimelineHitGeometry) -> u16 {
    let today = today_index(geometry);
    timed_rows(geometry)
        .find(|y| row_text(buffer, day_row(geometry, today, *y)).contains(" NOW "))
        .expect("the today column shows the now line")
}

#[tokio::test]
async fn the_today_column_gets_its_own_shade() {
    let (buffer, geometry) = empty_week(FIXTURE_DAY).await;
    let today = today_index(&geometry);
    let last_y = timed_rows(&geometry).end - 1;
    let background = |index: usize| {
        let column = geometry.day_columns[index].rect;
        buffer[(column.x + column.width - 1, last_y)].bg
    };
    assert_eq!(background(today), palette().today_shade);
    for (index, column) in geometry.day_columns.iter().enumerate() {
        if index == today {
            continue;
        }
        let expected = if is_weekend(column.date) {
            palette().weekend
        } else {
            Color::Reset
        };
        assert_eq!(background(index), expected, "{}", column.date);
    }
}

#[tokio::test]
async fn the_today_now_line_fills_the_column_with_now_in_the_middle() {
    let (buffer, geometry) = empty_week(FIXTURE_DAY).await;
    let today = today_index(&geometry);
    let row = day_row(&geometry, today, now_y(&buffer, &geometry));
    assert_eq!(row_text(&buffer, row), today_now_text(row.width));
    let cell = &buffer[(row.x, row.y)];
    assert_eq!((cell.symbol(), cell.fg), ("━", palette().today));
}

#[tokio::test]
async fn the_today_now_line_stays_on_top_of_an_event() {
    // The stand-up of today runs from 09:00 to 11:30 and covers the now row at 10:30.
    let (buffer, geometry) = week(FIXTURE_DAY, |events| {
        let standup = events
            .iter_mut()
            .find(|event| event.title == "Team stand-up")
            .unwrap();
        standup.end = standup.start + Duration::minutes(150);
    })
    .await;
    let today = today_index(&geometry);
    let y = now_y(&buffer, &geometry);
    let row = day_row(&geometry, today, y);
    assert_eq!(row_text(&buffer, row), today_now_text(row.width));
    for x in row.x..row.right() {
        assert_eq!(buffer[(x, y)].fg, palette().today);
        assert!(!buffer[(x, y)].modifier.contains(Modifier::REVERSED));
    }
    // The event box goes on above and below the line. The stand-up is selected, so its edges
    // are wide.
    assert_eq!(buffer[(row.x, y - 1)].symbol(), "▌");
    assert_eq!(buffer[(row.x, y + 1)].symbol(), "▌");
}

#[tokio::test]
async fn the_now_row_has_a_thin_line_in_the_other_days() {
    let (buffer, geometry) = empty_week(FIXTURE_DAY).await;
    let today = today_index(&geometry);
    let y = now_y(&buffer, &geometry);
    for (index, column) in geometry.day_columns.iter().enumerate() {
        if index == today {
            continue;
        }
        let first = &buffer[(column.rect.x, y)];
        assert_eq!(
            (first.symbol(), first.fg),
            ("┈", palette().today),
            "day {index}"
        );
    }
    // The rows above and below keep the grid.
    let other = geometry.day_columns[(today + 1) % geometry.day_columns.len()].rect;
    assert_ne!(buffer[(other.x, y - 1)].symbol(), "┈");
    assert_ne!(buffer[(other.x, y + 1)].symbol(), "┈");
}

#[tokio::test]
async fn an_event_box_covers_the_thin_now_lines() {
    let (buffer, geometry) = week(FIXTURE_DAY, |_| {}).await;
    // The seeded "Project planning" on the next day runs over the now row.
    let region = geometry
        .event_regions
        .iter()
        .find(|region| region.event_id.contains("planning"))
        .expect("the week shows the planning event");
    let rect = region.rect;
    for y in rect.y..rect.y + rect.height {
        let row = row_text(&buffer, Rect::new(rect.x, y, rect.width, 1));
        assert!(!row.contains('┈') && !row.contains('━'), "{row}");
    }
}

#[tokio::test]
async fn a_week_without_today_has_no_shade_and_no_now_line() {
    let (buffer, geometry) = empty_week(FIXTURE_DAY + Duration::days(14)).await;
    let area = geometry.timed_area;
    let rows = (area.y..area.y + area.height).map(|y| Rect::new(area.x, y, area.width, 1));
    let symbols = rows
        .clone()
        .map(|row| row_text(&buffer, row))
        .collect::<String>();
    assert!(!symbols.contains('┈'));
    assert!(!symbols.contains("NOW"));
    assert!(
        rows.flat_map(Rect::positions)
            .all(|position| { buffer[(position.x, position.y)].bg != palette().today_shade })
    );
}

/// Gives the header text of the today column and the color of its first cell. The header is
/// the first row of the view that names the day.
fn today_header(buffer: &Buffer, geometry: &TimelineHitGeometry) -> (String, Color) {
    let column = geometry.day_columns[today_index(geometry)].rect;
    (0..geometry.timed_area.y + geometry.timed_area.height)
        .map(|y| Rect::new(column.x, y, column.width, 1))
        .find(|row| row_text(buffer, *row).contains("WED 14"))
        .map(|row| {
            (
                row_text(buffer, row).trim().to_owned(),
                buffer[(row.x, row.y)].fg,
            )
        })
        .expect("the today column has a header")
}

#[tokio::test]
async fn the_today_header_points_to_the_uppercase_name_with_or_without_the_selection() {
    let (buffer, geometry) = empty_week(FIXTURE_DAY).await;
    assert_eq!(
        today_header(&buffer, &geometry),
        ("▶ WED 14 ◀".to_owned(), palette().today)
    );
    // A day level starts at the selected day, so the day before puts today in the second column.
    let (buffer, geometry) = empty_week(FIXTURE_DAY - Duration::days(1)).await;
    assert_eq!(
        today_header(&buffer, &geometry),
        ("▶ WED 14 ◀".to_owned(), palette().today)
    );
    let selected = geometry.day_columns[0].rect;
    let header_y = (0..geometry.timed_area.y + geometry.timed_area.height)
        .find(|y| {
            row_text(&buffer, Rect::new(selected.x, *y, selected.width, 1)).contains("Tue 13")
        })
        .unwrap();
    let selected = row_text(&buffer, Rect::new(selected.x, header_y, selected.width, 1));
    assert_eq!(selected.trim(), "▶ Tue 13");
}

#[test]
fn the_day_header_drops_its_triangles_when_the_date_does_not_fit() {
    let wednesday = FIXTURE_DAY;
    assert_eq!(
        day_header_text(wednesday, HeaderMark::Today, 10),
        "▶ WED 14 ◀"
    );
    assert_eq!(day_header_text(wednesday, HeaderMark::Today, 9), "WED 14");
    assert_eq!(
        day_header_text(wednesday, HeaderMark::Selected, 8),
        "▶ Wed 14"
    );
    assert_eq!(
        day_header_text(wednesday, HeaderMark::Selected, 7),
        "Wed 14"
    );
    assert_eq!(day_header_text(wednesday, HeaderMark::Plain, 16), "Wed 14");
}

#[test]
fn the_now_text_centers_now_and_drops_it_in_a_narrow_column() {
    assert_eq!(today_now_text(15), "━━━━━ NOW ━━━━━");
    assert_eq!(today_now_text(8), "━ NOW ━━");
    assert_eq!(today_now_text(6), "━━━━━━");
    assert_eq!(today_now_text(0), "");
}

#[tokio::test]
async fn the_selected_day_header_takes_the_accent() {
    let mut app = fixed_berlin_app(|_| {}).await;
    app.zoom = Zoom::Fortnight;
    app.active_date += Duration::days(1);
    let buffer = render_buffer(&mut app, 160, 40);
    let (x, y) = crate::ui::test_support::find_in_buffer(
        &buffer,
        &app.active_date.format("▶ %a %-d").to_string(),
    )
    .expect("the selected day shows its marker");
    assert_eq!(buffer[(x, y)].bg, tuilibr::frame::accent());
    assert_eq!(buffer[(x, y)].fg, Color::Black);
}
