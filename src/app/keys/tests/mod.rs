use super::{overlays::encode_url_component, *};

use crate::{
    app::{
        EventMutation,
        event_form::EditorMode,
        palette::PaletteCommand,
        test_support::{
            FIXED_DAY, app_on_fixed_day, app_with_mock_events, event_mutation, key, snapshot_event,
            snapshot_event_mut, status_text,
        },
    },
    config::Config,
    hit_test::CalendarHitTarget,
    model::{EventSpan, EventTimeInput, Snapshot},
};

use chrono::{DateTime, Duration, TimeZone, Utc};

use crossterm::event::KeyEventKind;

/// Opens the details of Architecture review with the given URL and location.
async fn details_with_link(url: &str, location: &str) -> App {
    let mut app = app_on_fixed_day().await;
    let event = snapshot_event_mut(&mut app, "mock-review");
    event.url = url.into();
    event.location = location.into();
    assert!(app.select_visible_event_id("mock-review"));
    app.handle_key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    app
}

mod actions;
mod normal;
mod overlays;
