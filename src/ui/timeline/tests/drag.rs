use super::*;

#[tokio::test]
async fn an_all_day_drag_paints_the_ghost_on_the_target_lane() {
    let mut app = dense_day_app(1, true).await;
    app.zoom = Zoom::Days(7);
    let area = Rect::new(0, 0, 120, 40);
    let content = crate::layout::FrameLayout::new(area, app.sidebar_visible).content;
    let events = app.visible_events();
    let layout = TimelineLayout::new(&app, content, &events).unwrap();
    // The rightmost day lies under the corner of the preview box.
    let (day_index, target) = layout
        .days
        .iter()
        .copied()
        .enumerate()
        .rev()
        .find(|(_, day)| *day != app.active_date)
        .unwrap();
    let lane = layout.all_day_lane(day_index, 0);
    drop(events);

    drag_to(
        &mut app,
        "dense-0",
        CalendarHitTarget::AllDayRow { date: target },
    );
    let buffer = crate::ui::test_support::render_buffer(&mut app, 120, 40);
    let contents = buffer
        .content
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect::<String>();
    assert!(row_text(&buffer, lane).starts_with("▷ Dense"), "{contents}");
    let cell = &buffer[(lane.x, lane.y)];
    assert_eq!(Some(cell.fg), accent_style().fg);
    assert!(cell.modifier.contains(accent_style().add_modifier));
    assert!(
        contents.contains(&format!("Target  all-day {target}")),
        "{contents}"
    );
}

#[tokio::test]
async fn an_all_day_drag_back_to_the_start_paints_no_ghost() {
    let mut app = dense_day_app(1, true).await;
    app.zoom = Zoom::Days(7);
    let start = app.active_date;
    drag_to(
        &mut app,
        "dense-0",
        CalendarHitTarget::AllDayRow {
            date: start + Duration::days(1),
        },
    );
    assert!(rendered_text(&mut app).contains('▷'));
    assert!(app.update_drag_preview(CalendarHitTarget::AllDayRow { date: start }));
    assert!(!rendered_text(&mut app).contains('▷'));
}

#[tokio::test]
async fn a_timed_drag_back_to_the_start_paints_no_ghost() {
    use chrono::Timelike as _;
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Days(1);
    crate::ui::test_support::pin_half_hour_rows(&mut app);
    let event = app.snapshot.events[0].clone();
    let local = event.start.with_timezone(&app.clock.zone());
    let minute = u16::try_from(local.hour() * 60 + local.minute()).unwrap();
    let date = local.date_naive();
    drag_to(
        &mut app,
        &event.id,
        CalendarHitTarget::TimedSlot {
            date,
            minute: minute + 60,
        },
    );
    assert!(rendered_text(&mut app).contains('▷'));
    assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot { date, minute }));
    assert!(!rendered_text(&mut app).contains('▷'));
}

/// Renders `app` at 120x60 and gives the symbols of the whole screen.
fn rendered_text(app: &mut App) -> String {
    crate::ui::test_support::render_buffer(app, 120, 60)
        .content
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect()
}
