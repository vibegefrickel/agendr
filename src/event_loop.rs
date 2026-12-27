//! The redraw cycle: draw, then wait for input, a worker update or the tick.

use agendr::{
    app::{App, AppCommand, EditorRequest, WorkerCommand, WorkerUpdate},
    backend::BackendState,
    channel::SendOrDrop as _,
    hit_test::CalendarHitGeometry,
    input::PointerEvent,
    terminal_input::pointer_event_from_crossterm,
    ui,
};
use anyhow::Result;
use crossterm::event::{Event, EventStream, MouseEvent};
use futures_util::{Stream, StreamExt};
use ratatui::{Terminal, backend::CrosstermBackend, layout::Rect};
use std::{io::Stdout, time::Duration};
use tokio::{
    signal::unix::{Signal, SignalKind, signal},
    sync::mpsc,
};
use tuilibr::{
    terminal::{LendError, Session, draw_synchronized},
    text_field::editor::{self, EditorError},
};

/// Owns the redraw cycle until the user quits or the input stream ends.
pub(crate) async fn run(
    app: &mut App,
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    session: &mut Session,
    commands: &mpsc::UnboundedSender<WorkerCommand>,
    mut updates: mpsc::UnboundedReceiver<WorkerUpdate>,
) -> Result<()> {
    let mut events = EventStream::new();
    let mut signals = QuitSignals::listen()?;
    // Input and worker updates wake the loop at once. The tick of 1 s only moves the
    // relative-time labels forward and expires the status messages.
    let mut redraw = tokio::time::interval(Duration::from_secs(1));
    // After a long `$EDITOR` session, the default `Burst` draws one frame per missed tick.
    redraw.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

    loop {
        let size = terminal.size()?;
        let area = Rect::new(0, 0, size.width, size.height);
        // A resize can zoom in to a level that fits, and that level shows another range.
        // The sync, the draw and the hit geometry of this frame share one `FrameView`.
        let (command, view) = ui::sync_timeline_viewport(app, area);
        if let Some(command) = command {
            commands.send_or_drop(app.dispatch(command));
        }
        draw_synchronized(terminal, |frame| ui::draw_view(frame, app, &view))?;
        let calendar_geometry = ui::calendar_hit_geometry_of(app, &view);
        match next_wake(&mut events, &mut updates, redraw.tick(), signals.received()).await {
            Wake::Event(None) => break,
            Wake::Event(Some(event)) => {
                // The key path and the pointer path leave the UI through one dispatch.
                if let Some(command) = handle_event(app, &event?, calendar_geometry.as_ref()) {
                    commands.send_or_drop(app.dispatch(command));
                }
            }
            Wake::Update(update) => apply_update(app, commands, update),
            Wake::Tick => {}
            Wake::Quit => app.should_quit = true,
        }
        if let Some(request) = app.take_editor_request() {
            // The poll thread of the stream reads the terminal and takes the keys from the
            // editor. A new stream starts after the edit.
            drop(events);
            take_stale_stream_wake();
            let (result, take_back) = run_editor(terminal, session, &mut signals, &request).await?;
            events = EventStream::new();
            // The worker updates of the edit wait in the channel. The next turns apply them.
            app.apply_editor_result(result);
            // After a failed take-back, the session is active again here. The next draw shows
            // whether the terminal works. A failed draw ends agendr.
            if let Some(error) = take_back {
                tracing::error!(%error, "agendr cannot take the terminal back from the editor");
                app.set_error(format!(
                    "agendr cannot take the terminal back from the editor: {error}"
                ));
            }
        }
        if app.should_quit {
            break;
        }
    }
    Ok(())
}

/// Takes the wake-up that a dropped `EventStream` leaves in the input reader of crossterm.
///
/// Without it, the first poll after the editor gets this wake-up together with the readiness of
/// a key that came during the edit. The poll then ends without the key, and the key waits in the
/// terminal until the next key comes.
fn take_stale_stream_wake() {
    if let Err(error) = crossterm::event::poll(Duration::ZERO) {
        tracing::debug!("the input poll after the stream drop failed: {error}");
    }
}

/// The reason why the redraw cycle wakes up.
enum Wake {
    /// A terminal event. `None` is the end of the input stream.
    Event(Option<std::io::Result<Event>>),
    Update(WorkerUpdate),
    Tick,
    /// SIGINT or SIGQUIT.
    Quit,
}

/// Waits for the next wake-up, with a worker update before a terminal event.
///
/// The order lets a key act on the results that the worker sent before the key. Without it,
/// `Tab` after `Ctrl-S` can see the details form before the confirmed save and ask about unsaved
/// changes.
async fn next_wake(
    events: &mut (impl Stream<Item = std::io::Result<Event>> + Unpin),
    updates: &mut mpsc::UnboundedReceiver<WorkerUpdate>,
    tick: impl Future,
    quit: impl Future<Output = ()>,
) -> Wake {
    tokio::select! {
        biased;
        Some(update) = updates.recv() => Wake::Update(update),
        event = events.next() => Wake::Event(event),
        () = quit => Wake::Quit,
        _ = tick => Wake::Tick,
    }
}

/// Gives the terminal to the external editor for one text and takes it back.
///
/// The outer error ends agendr, and `main` restores the terminal. It comes from a failed release,
/// when the editor did not run. It also comes from a lost terminal: the take-back failed before
/// raw mode, and a second `resume` left the session inactive. Then the edited text is lost.
///
/// The first value is the edit. The second value is the error of a failed take-back with an
/// active session. Then the edited text stays, and agendr runs on.
async fn run_editor(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    session: &mut Session,
    signals: &mut QuitSignals,
    request: &EditorRequest,
) -> Result<(Result<String, EditorError>, Option<std::io::Error>)> {
    // The editor holds this thread until it exits. The other worker threads of the runtime
    // run on. The loop does not read the signals, so a Ctrl-C in the editor does nothing.
    // `lend_keeping` makes the next draw paint every cell, also after a failed take-back.
    let lent = tokio::task::block_in_place(|| {
        session.lend_keeping(terminal, None, || {
            editor::edit_text(&request.text, request.multi_line)
        })
    });
    // A take-back that fails before raw mode leaves the session inactive. agendr never runs in
    // cooked mode, so it tries `resume` one more time and ends when the session stays inactive.
    let active = session.is_active();
    let (result, take_back) = keep_lent_value(lent, active, || {
        let resumed = session.resume();
        (resumed, session.is_active())
    })?;
    signals.discard_pending().await;
    Ok((result, take_back))
}

/// Keeps the edited text after a failed take-back while the session holds the terminal.
///
/// `active` is the state of the session after the lend. When it is false, `take_back_again`
/// runs `resume` once more and gives its result and the state after it. Only the state decides:
/// a `resume` that fails after raw mode leaves the session active, and agendr runs on. A session
/// that stays inactive gives a lost-terminal error, because agendr must not run in cooked mode.
/// A failed release stays an error, because the editor did not run.
fn keep_lent_value<T>(
    lent: Result<T, LendError<T>>,
    active: bool,
    take_back_again: impl FnOnce() -> (std::io::Result<()>, bool),
) -> std::io::Result<(T, Option<std::io::Error>)> {
    match lent {
        Ok(value) => Ok((value, None)),
        Err(LendError { error, value: None }) => Err(error),
        Err(LendError {
            error,
            value: Some(value),
        }) => {
            if active {
                return Ok((value, Some(error)));
            }
            match take_back_again() {
                (_, true) => Ok((value, Some(error))),
                (retry, false) => Err(lost_terminal(&error, retry.err().as_ref())),
            }
        }
    }
}

/// The error that ends agendr after the editor when the terminal stays out of raw mode, with the
/// first take-back error and the error of the second `resume`.
fn lost_terminal(error: &std::io::Error, retry: Option<&std::io::Error>) -> std::io::Error {
    let lost = "agendr lost the terminal after the editor, and the edited text is lost";
    let message = match retry {
        Some(retry) => format!("{lost}: {error}. The second take-back failed too: {retry}"),
        None => format!("{lost}: {error}"),
    };
    std::io::Error::new(error.kind(), message)
}

/// SIGINT and SIGQUIT of the whole session. Outside the editor, they end agendr like `q`.
///
/// A tokio signal stream replaces the default action of its signal. `Session::lend_keeping` ends
/// the raw mode, so the terminal sends `Ctrl-C` and `Ctrl-\` as signals to agendr and to the
/// editor. The loop does not read the streams while the editor runs, and it drops these signals
/// after the edit. In raw mode, `Ctrl-C` is a key and sends no signal.
struct QuitSignals {
    interrupt: Signal,
    quit: Signal,
}

impl QuitSignals {
    /// The time after an edit in which a signal still belongs to the edit.
    ///
    /// The signal driver of tokio can deliver a signal a moment after the editor exits.
    const EDIT_SETTLE: Duration = Duration::from_millis(100);

    /// Starts the two streams for the whole session.
    fn listen() -> std::io::Result<Self> {
        Ok(Self {
            interrupt: signal(SignalKind::interrupt())?,
            quit: signal(SignalKind::quit())?,
        })
    }

    /// Waits for the next SIGINT or SIGQUIT.
    async fn received(&mut self) {
        tokio::select! {
            _ = self.interrupt.recv() => {}
            _ = self.quit.recv() => {}
        }
    }

    /// Drops the signals of the edit, so that a `Ctrl-C` in the editor does not end agendr.
    async fn discard_pending(&mut self) {
        let settled = tokio::time::sleep(Self::EDIT_SETTLE);
        tokio::pin!(settled);
        loop {
            tokio::select! {
                received = self.interrupt.recv() => if received.is_none() { break },
                received = self.quit.recv() => if received.is_none() { break },
                () = &mut settled => break,
            }
        }
    }
}

/// Turns one terminal event into the command that the UI sends to the worker.
fn handle_event(
    app: &mut App,
    event: &Event,
    calendar_geometry: Option<&CalendarHitGeometry>,
) -> Option<AppCommand> {
    match event {
        Event::Key(key) => app.handle_key(*key),
        Event::Mouse(mouse) => handle_mouse(app, *mouse, calendar_geometry),
        Event::FocusLost => {
            app.handle_pointer(PointerEvent::cancel());
            None
        }
        // A resize needs no arm. The loop runs again, and `draw` resizes the buffers to the
        // new terminal size.
        _ => None,
    }
}

/// Runs a pointer event and returns the command of its action or of its range change.
fn handle_mouse(
    app: &mut App,
    mouse: MouseEvent,
    calendar_geometry: Option<&CalendarHitGeometry>,
) -> Option<AppCommand> {
    let pointer = pointer_event_from_crossterm(mouse)?;
    let range_before = app.view_range();
    let action = app.handle_pointer_with_hit_test(pointer, calendar_geometry);
    // A drag gives a normal action. The event changes only after the worker accepts the
    // update request.
    let command = action.and_then(|action| {
        app.cancel_drag_session();
        app.execute_action(action)
    });
    // A click on a Month padding cell can move the grid to another month.
    command.or_else(|| app.range_request_after_change(range_before))
}

/// Applies a worker update. If the backend comes back, refreshes the cache window and loads the
/// visible range.
///
/// A new helper does not report the changes of its downtime. The `Refresh` releases the stale
/// coverage outside the window and fetches the visible part of it again. The `EnsureRange` then
/// loads a visible range that a failed load left without coverage.
fn apply_update(
    app: &mut App,
    commands: &mpsc::UnboundedSender<WorkerCommand>,
    update: WorkerUpdate,
) {
    let recovered = matches!(update, WorkerUpdate::BackendState(BackendState::Connected))
        && !matches!(app.backend.state, BackendState::Connected);
    app.apply_update(update);
    if recovered {
        commands.send_or_drop(WorkerCommand::Refresh);
        commands.send_or_drop(WorkerCommand::EnsureRange(app.visible_range_request()));
    }
}

#[cfg(test)]
mod tests {
    use super::{
        App, BackendState, Wake, WorkerCommand, WorkerUpdate, apply_update, keep_lent_value,
        next_wake,
    };
    use agendr::{config::Config, model::Snapshot};
    use crossterm::event::{Event, KeyCode, KeyEvent};
    use std::{future::pending, io};
    use tokio::sync::mpsc;
    use tuilibr::terminal::LendError;

    /// A lend whose take-back failed after the editor gave "edited text".
    fn failed_take_back() -> Result<&'static str, LendError<&'static str>> {
        Err(LendError {
            error: io::Error::other("no terminal"),
            value: Some("edited text"),
        })
    }

    /// A second take-back that the test must not reach: it fails and leaves the session inactive.
    fn no_second_take_back() -> (io::Result<()>, bool) {
        (
            Err(io::Error::other("an unexpected second take-back")),
            false,
        )
    }

    #[test]
    fn a_failed_take_back_of_an_active_session_keeps_the_edited_text_and_gives_the_error() {
        let (value, take_back) =
            keep_lent_value(failed_take_back(), true, no_second_take_back).unwrap();
        assert_eq!(value, "edited text");
        assert_eq!(take_back.unwrap().to_string(), "no terminal");
    }

    #[test]
    fn a_second_take_back_that_activates_the_session_keeps_the_text_and_names_the_first_error() {
        let mut retries = 0;
        let (value, take_back) = keep_lent_value(failed_take_back(), false, || {
            retries += 1;
            (Ok(()), true)
        })
        .unwrap();
        assert_eq!(retries, 1);
        assert_eq!(value, "edited text");
        assert_eq!(take_back.unwrap().to_string(), "no terminal");
    }

    #[test]
    fn a_second_take_back_that_fails_after_raw_mode_keeps_the_text() {
        let (value, take_back) = keep_lent_value(failed_take_back(), false, || {
            (Err(io::Error::other("no alternate screen")), true)
        })
        .unwrap();
        assert_eq!(value, "edited text");
        assert_eq!(take_back.unwrap().to_string(), "no terminal");
    }

    #[test]
    fn a_failed_second_take_back_ends_agendr_with_a_lost_terminal() {
        let error = keep_lent_value(failed_take_back(), false, || {
            (Err(io::Error::other("still no terminal")), false)
        })
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            "agendr lost the terminal after the editor, and the edited text is lost: no \
             terminal. The second take-back failed too: still no terminal"
        );
    }

    #[test]
    fn a_session_that_stays_inactive_after_the_second_take_back_ends_agendr() {
        let error = keep_lent_value(failed_take_back(), false, || (Ok(()), false)).unwrap_err();
        assert_eq!(
            error.to_string(),
            "agendr lost the terminal after the editor, and the edited text is lost: no terminal"
        );
    }

    #[test]
    fn a_failed_release_stays_an_error_because_the_editor_did_not_run() {
        let lent = Err(LendError::<&str> {
            error: io::Error::other("no release"),
            value: None,
        });
        let mut retries = 0;
        let error = keep_lent_value(lent, false, || {
            retries += 1;
            (Ok(()), true)
        })
        .unwrap_err();
        assert_eq!(retries, 0);
        assert_eq!(error.to_string(), "no release");
    }

    #[test]
    fn a_lend_with_a_take_back_gives_the_value_without_an_error() {
        let lent = Ok::<_, LendError<&str>>("edited text");
        let (value, take_back) = keep_lent_value(lent, true, no_second_take_back).unwrap();
        assert_eq!(value, "edited text");
        assert!(take_back.is_none());
    }

    #[tokio::test]
    async fn a_waiting_worker_update_wakes_the_loop_before_a_waiting_key() {
        let (sender, mut updates) = mpsc::unbounded_channel();
        // Without the order, `select!` starts at a random one of its four branches and takes the
        // first ready one. The update then comes first in 3 of 4 rounds, so 64 rounds pass by
        // chance in about 1 of 10^8 runs.
        for _ in 0..64 {
            sender.send(WorkerUpdate::Syncing(true)).unwrap();
            let mut events =
                futures_util::stream::iter([Ok(Event::Key(KeyEvent::from(KeyCode::Tab)))]);
            let wake = next_wake(&mut events, &mut updates, pending::<()>(), pending()).await;
            assert!(matches!(wake, Wake::Update(WorkerUpdate::Syncing(true))));
        }
    }

    #[test]
    fn a_backend_that_comes_back_refreshes_the_window_and_loads_the_visible_range() {
        let mut app = App::new(Config::default(), Snapshot::default());
        app.apply_update(WorkerUpdate::BackendState(BackendState::Disconnected));
        let (sender, mut commands) = mpsc::unbounded_channel();

        apply_update(
            &mut app,
            &sender,
            WorkerUpdate::BackendState(BackendState::Connected),
        );

        assert!(matches!(commands.try_recv(), Ok(WorkerCommand::Refresh)));
        let Ok(WorkerCommand::EnsureRange(request)) = commands.try_recv() else {
            panic!("the recovery must load the visible range");
        };
        assert_eq!(request.id, app.visible_range_request_id);
        commands.try_recv().unwrap_err();
    }
}
