use super::*;

/// Gives the time grids of the TwoWeek at 120x40 after the viewport sync of a draw.
fn two_week_grids(app: &mut App) -> (ratatui::buffer::Buffer, Vec<TimelineLayout>) {
    let buffer = crate::ui::test_support::render_buffer(app, 120, 40);
    let content =
        crate::layout::FrameLayout::new(Rect::new(0, 0, 120, 40), app.sidebar_visible).content;
    let events = app.visible_events();
    let grids = TimelineLayout::grids(app, content, &events).unwrap();
    (buffer, grids)
}

/// Gives the top left point of the first match of `needle` in the buffer.
fn find_in_buffer(buffer: &ratatui::buffer::Buffer, needle: &str) -> Option<(u16, u16)> {
    let length = u16::try_from(needle.chars().count()).unwrap();
    (0..buffer.area.height).find_map(|y| {
        (0..buffer.area.width.saturating_sub(length)).find_map(|x| {
            (row_text(buffer, Rect::new(x, y, length, 1)) == needle).then_some((x, y))
        })
    })
}

#[tokio::test]
async fn the_two_week_shows_the_now_marker_only_in_the_grid_of_today() {
    let mut app = crate::ui::test_support::fixed_berlin_app(|_| {}).await;
    app.zoom = Zoom::TwoWeek;
    let today = app.clock.today();
    // Today lies in the upper grid, then in the lower grid one week later.
    for (active_date, grid_index) in [(today, 0), (today - Duration::days(7), 1)] {
        app.active_date = active_date;
        let (buffer, grids) = two_week_grids(&mut app);
        let grid = &grids[grid_index];
        let day_index = grid.days.iter().position(|day| *day == today).unwrap();
        let cell = grid.day_cell(day_index);
        let (x, y) = find_in_buffer(&buffer, "━").expect("the now marker is drawn");
        assert_eq!(x, cell.x, "{active_date}");
        assert!(row_text(&buffer, Rect::new(cell.x, y, cell.width, 1)).contains(" NOW "));
        assert!((cell.y..cell.bottom()).contains(&y), "{active_date}");
        // The marker shows once.
        let rest = Rect::new(0, y + 1, 120, 40 - y - 1);
        assert!(
            (rest.y..rest.bottom())
                .all(|row| !row_text(&buffer, Rect::new(0, row, 120, 1)).contains("NOW"))
        );
    }
}

#[tokio::test]
async fn the_two_week_draws_two_week_headers_with_their_own_week_numbers() {
    let mut app = crate::ui::test_support::fixed_berlin_app(|_| {}).await;
    app.zoom = Zoom::TwoWeek;
    let (buffer, grids) = two_week_grids(&mut app);
    for grid in &grids {
        let week = grid.days[3].iso_week().week();
        let corner = Rect::new(grid.label_column().x, grid.inner.y, 3, 1);
        assert_eq!(row_text(&buffer, corner), format!("W{week:02}"));
        let header = row_text(&buffer, grid.day_header(0));
        assert!(header.contains(&grid.days[0].day().to_string()), "{header}");
    }
    assert_eq!(grids[1].days[0], grids[0].days[0] + Duration::days(7));
}

#[tokio::test]
async fn a_two_week_timed_drag_paints_the_ghost_in_the_grid_of_the_target_day() {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::TwoWeek;
    let (_, grids) = two_week_grids(&mut app);
    let target = grids[1].days[2];
    drag_to(
        &mut app,
        "dense-0",
        CalendarHitTarget::TimedSlot {
            date: target,
            minute: 14 * 60,
        },
    );
    let (buffer, grids) = two_week_grids(&mut app);
    let Some(DragPreview::Timed {
        proposed_start,
        proposed_end,
        ..
    }) = app.drag_preview()
    else {
        panic!("the drag shows a timed preview");
    };
    assert!(
        grids[0]
            .range_rects(proposed_start, proposed_end)
            .is_empty()
    );
    let rects = grids[1].range_rects(proposed_start, proposed_end);
    assert_eq!(rects.len(), 1);
    assert_eq!(rects[0].x, grids[1].day_cell(2).x);
    assert!(row_text(&buffer, rects[0]).starts_with('▷'), "{rects:?}");
}

#[tokio::test]
async fn a_muted_rule_separates_the_two_two_week_grids() {
    let mut app = crate::ui::test_support::fixed_berlin_app(|_| {}).await;
    app.zoom = Zoom::TwoWeek;
    let (buffer, grids) = two_week_grids(&mut app);
    let rule = Rect::new(
        grids[0].inner.x,
        grids[0].inner.bottom(),
        grids[0].inner.width,
        1,
    );
    assert_eq!(rule.y + 1, grids[1].inner.y);
    assert_eq!(row_text(&buffer, rule), "─".repeat(usize::from(rule.width)));
    assert_eq!(buffer[(rule.x, rule.y)].fg, palette().border_muted);
    // No rule below the lower grid.
    let below = Rect::new(rule.x, grids[1].inner.bottom(), rule.width, 1);
    assert!(!row_text(&buffer, below).contains('─'));
}
