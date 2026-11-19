//! Test helpers that the tests of several app modules share.

use crate::{
    app::{
        App, AppCommand, CalendarDeleteConfirmation, CalendarForm, CalendarTextForm, Clock,
        DeleteFlow, EventForm, EventMutation, Modal, QueryList, RecurringMutation, WorkerCommand,
    },
    backend::CalendarBackend,
    config::Config,
    layout::local_midnight_in,
    model::{AuthorizationStatus, Event, Snapshot},
};
use chrono::{Duration, NaiveDate, TimeZone, Utc};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub(super) async fn app_with_mock_events() -> (App, crate::backend::MockBackend) {
    let backend = crate::backend::MockBackend::seeded();
    let snapshot = Snapshot {
        calendars: backend.calendars().await.unwrap(),
        events: backend
            .events(
                Utc::now() - Duration::days(7),
                Utc::now() + Duration::days(7),
                &[],
            )
            .await
            .unwrap(),
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    };
    (App::new(Config::default(), snapshot), backend)
}

/// The day of `app_on_fixed_day`. The mock all-day events also fall on this day.
pub(super) const FIXED_DAY: NaiveDate = match NaiveDate::from_ymd_opt(2026, 9, 10) {
    Some(date) => date,
    None => panic!("the fixed day must be a valid date"),
};

/// Gives the mock events at the single-day zoom on `FIXED_DAY` at 10:00 in Europe/Berlin.
/// The fixed clock makes a test independent of the time of the run.
pub(super) async fn app_on_fixed_day() -> App {
    let zone = chrono_tz::Europe::Berlin;
    let backend = crate::backend::MockBackend::seeded_at_in(&zone, FIXED_DAY);
    let start = local_midnight_in(&zone, FIXED_DAY - Duration::days(7));
    let end = local_midnight_in(&zone, FIXED_DAY + Duration::days(7));
    let snapshot = Snapshot {
        calendars: backend.calendars().await.unwrap(),
        events: backend.events(start, end, &[]).await.unwrap(),
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(start),
    };
    let now = zone
        .from_local_datetime(&FIXED_DAY.and_hms_opt(10, 0, 0).unwrap())
        .unwrap();
    let mut app = App::with_clock(Config::default(), snapshot, Clock::Fixed(now));
    app.zoom = crate::app::Zoom::Days(1);
    app.active_date = FIXED_DAY;
    app
}

pub(super) fn timeline_event(
    template: &Event,
    day: NaiveDate,
    start: u16,
    end: u16,
    title: &str,
) -> Event {
    let mut event = template.clone();
    event.id = format!("viewport-{title}-{start}");
    event.title = title.into();
    event.all_day = false;
    event.all_day_start_date = None;
    event.all_day_end_date_exclusive = None;
    let midnight = local_midnight_in(&Clock::System.zone(), day);
    event.start = midnight + Duration::minutes(i64::from(start));
    event.end = midnight + Duration::minutes(i64::from(end));
    event
}

/// Gives a copy of the snapshot event `id`, so that a test can compare it after a change.
pub(super) fn snapshot_event(app: &App, id: &str) -> Event {
    app.snapshot
        .events
        .iter()
        .find(|event| event.id == id)
        .unwrap()
        .clone()
}

/// Gives the snapshot event `id` for a change of the test data.
pub(super) fn snapshot_event_mut<'a>(app: &'a mut App, id: &str) -> &'a mut Event {
    app.snapshot
        .events
        .iter_mut()
        .find(|event| event.id == id)
        .unwrap()
}

/// Gives the text of the status line, so that a test compares it with a string.
pub(super) fn status_text(app: &App) -> Option<&str> {
    app.status().map(|status| status.text.as_str())
}

pub(super) fn key(character: char) -> KeyEvent {
    KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE)
}

/// Dispatches a handler result like the main loop and gives the session of its event change.
pub(super) fn dispatch_session(app: &mut App, command: impl Into<AppCommand>) -> u64 {
    let WorkerCommand::MutateEvent { session, .. } = app.dispatch(command.into()) else {
        panic!("the command must be an event change");
    };
    session
}

/// Gives the event change of a handler result, so that a test can match its fields.
pub(super) fn event_mutation(command: Option<AppCommand>) -> Option<EventMutation> {
    match command? {
        AppCommand::Event(mutation) => Some(mutation),
        AppCommand::Worker(_) => None,
    }
}

/// Text edits of a form without the App, so that the form tests need no key events.
impl EventForm {
    /// Types `character` at the cursor of the selected field, as the key handler does.
    pub(super) fn push(&mut self, character: char, clock: Clock) {
        self.edit_selected(clock, |field| field.insert(character));
    }

    /// Deletes the character before the cursor of the selected field.
    pub(super) fn backspace(&mut self, clock: Clock) {
        self.edit_selected(clock, crate::text_field::TextField::delete_before);
    }

    /// Applies one edit to the selected field and runs the checks after a text change.
    fn edit_selected(
        &mut self,
        clock: Clock,
        edit: impl FnOnce(&mut crate::text_field::TextField) -> bool,
    ) {
        if self.focused_text_field_mut().is_some_and(edit) {
            self.after_text_change(clock);
        }
    }
}

/// Read accessors of the modal state, so that the tests need no match per assertion.
impl App {
    /// Gives the pending change of the open recurring scope question.
    pub(super) fn recurring_mutation(&self) -> Option<&RecurringMutation> {
        match self.modal()? {
            Modal::RecurringScope(pending) => Some(pending),
            _ => None,
        }
    }

    /// Gives the open delete confirmation.
    pub(super) fn delete_flow(&self) -> Option<&DeleteFlow> {
        match self.modal()? {
            Modal::Delete(flow) => Some(flow),
            _ => None,
        }
    }

    /// Gives the open search or palette.
    pub(super) fn query_list(&self) -> Option<&QueryList> {
        match self.modal()? {
            Modal::Search(list) | Modal::Palette(list) => Some(list),
            _ => None,
        }
    }

    /// Sets the zoom level as a zoom key does, and asks for the new range. A test reaches a
    /// level without the steps between.
    pub(crate) fn zoom_to(&mut self, zoom: crate::app::Zoom) -> AppCommand {
        self.set_zoom(zoom);
        self.close_all_modals();
        WorkerCommand::EnsureRange(self.visible_range_request()).into()
    }

    /// Gives a mutable reference to the open search or palette.
    pub(super) fn query_list_mut(&mut self) -> Option<&mut QueryList> {
        match self.modal_mut()? {
            Modal::Search(list) | Modal::Palette(list) => Some(list),
            _ => None,
        }
    }

    /// Gives the input line of the open insert line or date jump.
    pub(super) fn input_line(&self) -> Option<&str> {
        match self.modal()? {
            Modal::InsertLine(input) | Modal::DateJump(input) => Some(input.text()),
            _ => None,
        }
    }

    /// Gives the scroll offset of the Details frame, also below another overlay.
    pub(super) fn detail_scroll(&self) -> Option<u16> {
        self.modal_stack.iter().rev().find_map(|modal| match modal {
            Modal::Details { scroll } => Some(*scroll),
            _ => None,
        })
    }

    /// Gives the scroll offset of the open Help overlay.
    pub(super) fn help_scroll(&self) -> Option<u16> {
        match self.modal()? {
            Modal::Help { scroll } => Some(*scroll),
            _ => None,
        }
    }

    /// Gives the open create-calendar form.
    pub(super) fn calendar_form_mut(&mut self) -> Option<&mut CalendarForm> {
        match self.modal_mut()? {
            Modal::CalendarCreate(form) => Some(form),
            _ => None,
        }
    }

    /// Gives the open rename or color form.
    pub(super) fn calendar_text_form_mut(&mut self) -> Option<&mut CalendarTextForm> {
        match self.modal_mut()? {
            Modal::CalendarEdit(form) => Some(form),
            _ => None,
        }
    }

    /// Gives the open calendar delete confirmation.
    pub(super) fn calendar_delete_confirmation(&self) -> Option<&CalendarDeleteConfirmation> {
        match self.modal()? {
            Modal::CalendarDeleteConfirm(confirmation) => Some(confirmation),
            _ => None,
        }
    }
}

/// Opens the search with `query` as the only overlay, as if the user typed it.
pub(super) fn open_search(app: &mut App, query: &str) {
    app.reset_modals_to(Modal::Search(QueryList {
        query: query.into(),
        ..QueryList::default()
    }));
    app.refresh_search_results();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_accessors_give_nothing_for_another_overlay() {
        let (mut app, _) = app_with_mock_events().await;
        app.enter_modal(Modal::Help { scroll: 0 });
        assert!(app.recurring_mutation().is_none());
        assert!(app.delete_flow().is_none());
        assert!(app.query_list().is_none());
        assert!(app.query_list_mut().is_none());
        assert!(app.input_line().is_none());
        assert!(app.calendar_form_mut().is_none());
        assert!(app.calendar_text_form_mut().is_none());
        assert!(app.calendar_delete_confirmation().is_none());
        assert_eq!(app.help_scroll(), Some(0));
        app.enter_modal(Modal::Details { scroll: 0 });
        assert!(app.help_scroll().is_none());
        assert_eq!(app.detail_scroll(), Some(0));
    }
}
