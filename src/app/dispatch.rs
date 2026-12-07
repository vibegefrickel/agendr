//! The boundary between the UI handlers and the worker. A handler returns an `AppCommand`, and
//! `App::dispatch` turns it into the `WorkerCommand` that leaves the UI.

use crate::app::{
    App,
    worker::{EventMutation, WorkerCommand},
};

/// What a key, pointer or command line handler asks for. Only `App::dispatch` makes a worker
/// command from it, so that each event change gets its session at the moment it leaves the UI.
#[derive(Debug)]
#[expect(
    clippy::large_enum_variant,
    reason = "a handler result lives for one dispatch, and a Box breaks the nested test patterns"
)]
pub enum AppCommand {
    /// A command that the worker runs as it is.
    Worker(WorkerCommand),
    /// An event change. `App::dispatch` gives it a session and stages its undo record.
    Event(EventMutation),
}

impl From<WorkerCommand> for AppCommand {
    /// Lets a handler return a worker command with `.into()`.
    fn from(command: WorkerCommand) -> Self {
        Self::Worker(command)
    }
}

impl From<EventMutation> for AppCommand {
    /// Lets a handler return an event change with `.into()`.
    fn from(mutation: EventMutation) -> Self {
        Self::Event(mutation)
    }
}

impl App {
    /// Sends one handler result out of the UI. The key path and the pointer path both use it,
    /// so that an event change always gets a session and a pending undo record.
    pub fn dispatch(&mut self, command: AppCommand) -> WorkerCommand {
        match command {
            AppCommand::Worker(command) => command,
            AppCommand::Event(mutation) => {
                let session = self.begin_mutation_session();
                // Only the editor that sends this change closes on its reply.
                self.editor_mutation_session = self.editor_is_open().then_some(session);
                self.note_dispatched_mutation(session, &mutation);
                WorkerCommand::MutateEvent {
                    session,
                    mutation: Box::new(mutation),
                }
            }
        }
    }

    /// Starts a new mutation session. Only replies with this session can change the active
    /// editor, so that an old helper reply never closes or overwrites a newer editor session.
    fn begin_mutation_session(&mut self) -> u64 {
        self.next_mutation_session = self.next_mutation_session.wrapping_add(1).max(1);
        let session = self.next_mutation_session;
        self.active_mutation_session = Some(session);
        session
    }

    /// Tells a reply for the active editor session from a stale reply.
    pub(super) fn mutation_session_is_current(&self, session: u64) -> bool {
        self.active_mutation_session == Some(session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::{Mode, WorkerUpdate, test_support::app_with_mock_events, worker::MutationEffect},
        model::EventDraft,
    };

    #[tokio::test]
    async fn stale_mutation_completion_cannot_close_a_newer_editor_session() {
        let (mut app, _) = app_with_mock_events().await;
        let first = app.snapshot.events[0].clone();
        let second = app.snapshot.events[1].clone();
        app.begin_edit_event(first);
        let first_command = app.dispatch(
            EventMutation::Create {
                event: EventDraft::new_fixed("work".into(), app.active_date),
            }
            .into(),
        );
        let WorkerCommand::MutateEvent {
            session: first_session,
            ..
        } = first_command
        else {
            panic!("event mutation must receive a session");
        };

        // The editor refuses to open while a change is pending, so the test opens it directly.
        app.open_event_form(crate::app::event_form::EventForm::from_event(
            &second,
            &app.snapshot.calendars,
            &app.clock,
        ));
        let second_command = app.dispatch(
            EventMutation::Create {
                event: EventDraft::new_fixed(second.calendar_id.clone(), app.active_date),
            }
            .into(),
        );
        let WorkerCommand::MutateEvent {
            session: second_session,
            ..
        } = second_command
        else {
            panic!("event mutation must receive a session");
        };
        assert_ne!(first_session, second_session);

        app.apply_update(WorkerUpdate::MutationSucceeded {
            session: first_session,
            effect: MutationEffect::Created {
                event_id: "stale-created".into(),
                interval: (second.start, second.end),
            },
        });
        assert_eq!(app.mode(), Mode::Form);
        assert_eq!(app.event_form().unwrap().title.text(), second.title);
        assert_eq!(app.active_mutation_session, Some(second_session));
    }

    #[test]
    fn a_worker_command_leaves_the_ui_without_a_session() {
        let mut app = App::new(
            crate::config::Config::default(),
            crate::model::Snapshot::default(),
        );
        let command = app.dispatch(WorkerCommand::Refresh.into());
        assert!(matches!(command, WorkerCommand::Refresh));
        assert_eq!(app.active_mutation_session, None);
    }
}
