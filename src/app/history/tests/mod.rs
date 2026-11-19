use super::*;

use crate::{
    app::{
        AppCommand, Modal, QueryList, WorkerCommand,
        action::UserAction,
        drag::EventMoveTarget,
        palette::PaletteCommand,
        test_support::{
            app_with_mock_events, dispatch_session, key, snapshot_event, snapshot_event_mut,
            status_text,
        },
        worker::WorkerUpdate,
    },
    model::{Alarm, Event, EventSpan, EventTimeInput, RecurrenceMutationScope},
};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use jiff::SignedDuration;

/// Moves `event` one hour later through the key path and gives the session of the move.
fn move_one_hour_later(app: &mut App, event: &Event) -> u64 {
    let command = app
        .execute_action(UserAction::MoveEvent {
            event_id: event.id.clone(),
            target: EventMoveTarget::Timed {
                start: event.start + SignedDuration::from_hours(1),
                end: event.end + SignedDuration::from_hours(1),
            },
        })
        .expect("a movable event must produce an update");
    dispatch_session(app, command)
}

/// Gives the provider reply of a one-hour move of `event`.
fn moved_one_hour_later(session: u64, event: &Event) -> WorkerUpdate {
    WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: event.id.clone(),
            before_interval: (event.start, event.end),
            after_interval: (
                event.start + SignedDuration::from_hours(1),
                event.end + SignedDuration::from_hours(1),
            ),
            recurrence_scope: None,
        },
    }
}

mod record;
mod replay;
mod replies;
