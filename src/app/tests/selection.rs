use super::*;
use crate::app::test_support::{FIXED_DAY, app_on_fixed_day};
use jiff::{SignedDuration, ToSpan as _};

fn tab() -> KeyEvent {
    KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE)
}

#[tokio::test]
async fn tab_walks_the_fortnight_in_the_order_of_the_screen() {
    let mut app = app_on_fixed_day().await;
    let template = app.snapshot.events[0].clone();
    let mut all_day = template.clone();
    all_day.id = "fortnight-all-day".into();
    all_day.all_day = true;
    all_day.all_day_start_date = Some(FIXED_DAY);
    all_day.all_day_end_date_exclusive = Some(FIXED_DAY + 1.day());
    all_day.start = local_midnight_in(&app.clock.zone(), FIXED_DAY);
    all_day.end = all_day.start + SignedDuration::from_hours(24);
    let mut overnight = template;
    overnight.id = "fortnight-overnight".into();
    overnight.all_day = false;
    overnight.all_day_start_date = None;
    overnight.all_day_end_date_exclusive = None;
    overnight.start =
        local_midnight_in(&app.clock.zone(), FIXED_DAY) - SignedDuration::from_hours(2);
    overnight.end = overnight.start + SignedDuration::from_hours(4);
    app.snapshot.events = vec![overnight, all_day];
    app.zoom = Zoom::Fortnight;
    app.clear_event_selection();

    let selected = |app: &App| app.selected_event_ref().map(|event| event.id.clone());
    assert!(app.handle_key(tab()).is_none());
    assert_eq!(selected(&app).as_deref(), Some("fortnight-all-day"));
    assert!(app.handle_key(tab()).is_none());
    assert_eq!(selected(&app).as_deref(), Some("fortnight-overnight"));
}
