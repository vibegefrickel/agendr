//! The press that starts a drag, the way a user does it.

use agendr::app::App;
use agendr::hit_test::CalendarHitTarget;
use agendr::input::{PointerAction, PointerButton, PointerEvent, PointerPosition};
use ratatui::layout::Rect;

/// Presses the cell of the first day of the event in a 120x40 frame.
///
/// If the frame shows no cell of the event, the function gives `false`.
/// `src/ui/test_support.rs` holds the copy for the unit tests. Change both together.
pub(crate) fn press_on_event(app: &mut App, event_id: &str) -> bool {
    let area = Rect::new(0, 0, 120, 40);
    let Some(geometry) = agendr::ui::calendar_hit_geometry(app, area) else {
        return false;
    };
    let target = CalendarHitTarget::ExistingEvent {
        event_id: event_id.into(),
    };
    let first_date = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == event_id)
        .map(|event| {
            event.all_day_date_range().map_or_else(
                || event.start.to_zoned_datetime(app.clock.zone()).date(),
                |(start_date, _)| start_date,
            )
        });
    let cells = || (0..area.height).flat_map(|y| (0..area.width).map(move |x| (x, y)));
    let on_event = |&(x, y): &(u16, u16)| geometry.hit_test(x, y) == target;
    // The cell of the first day gives a grab offset of zero. An event that starts before the
    // frame has no such cell, so the first cell of the event is the fallback.
    let Some((x, y)) = cells()
        .find(|cell| {
            on_event(cell)
                && match geometry.drop_hit_test(cell.0, cell.1) {
                    CalendarHitTarget::TimedSlot { date, .. }
                    | CalendarHitTarget::AllDayRow { date }
                    | CalendarHitTarget::EmptyCalendarCell { date } => Some(date) == first_date,
                    _ => false,
                }
        })
        .or_else(|| cells().find(on_event))
    else {
        return false;
    };
    let press = PointerEvent {
        position: Some(PointerPosition { x, y }),
        button: Some(PointerButton::Primary),
        action: PointerAction::Press,
    };
    app.handle_pointer_with_hit_test(press, Some(&geometry));
    app.drag_session.event_id.as_deref() == Some(event_id)
}
