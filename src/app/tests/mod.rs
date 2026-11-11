use super::*;
use crate::{
    app::test_support::{
        app_with_mock_events, dispatch_session, key, open_search, status_text, timeline_event,
    },
    backend::CalendarBackend,
    hit_test::CalendarHitGeometry,
    input::{PointerAction, PointerEvent},
    layout::local_midnight_in,
    model::{
        AuthorizationStatus, CalendarDateRange, Event, EventDraft, EventSpan,
        RecurrenceMutationScope,
    },
};
use chrono::{Datelike, Duration, TimeZone};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

mod navigation;
mod selection;
mod snapshot;
mod today;
mod updates;
mod visible_range;
mod zoom;
