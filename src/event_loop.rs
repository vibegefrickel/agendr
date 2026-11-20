//! The redraw cycle: draw, then wait for input, a worker update or the tick.

use agendr::{
    app::{App, AppCommand, EditorRequest, WorkerCommand, WorkerUpdate},
    backend::BackendState,
    channel::SendOrDrop as _,
    hit_test::CalendarHitGeometry,
    terminal_input::{pointer_cancel_from_focus_loss, pointer_event_from_crossterm},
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
    terminal::{LendError, Session, draw_synchronized, repaint_on_next_draw},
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
            // The next draw shows whether the terminal works. A failed draw ends agendr.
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

/// Takes the wake-up that the drop of an `EventStream` leaves in the shared input reader of
/// crossterm. Without it, the first poll after the editor gets this wake-up together with the
/// readiness of a key that came during the edit. The poll then ends without the key, and the
/// key waits in the terminal until the next key comes.
fn take_stale_stream_wake() {
    if let Err(error) = crossterm::event::poll(Duration::ZERO) {
        tracing::debug!("the input poll after the stream drop failed: {error}");
    }
}

/// The reason why the redraw cycle wakes up.
enum Wake {
    /// A terminal event. `None` is the end of the input stream.
    Event(Option<std::io::Result<Event>>),
    /// An update of the worker.
    Update(WorkerUpdate),
    /// The redraw tick.
    Tick,
    /// SIGINT or SIGQUIT.
    Quit,
}

/// Waits for the next wake-up. A worker update comes before a terminal event, so that a key
/// acts on the results that the worker sent before the key. Without the order, `Tab` after
/// `Ctrl-S` can see the details form before the confirmed save and ask about unsaved changes.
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
/// The outer error is a failed release of the terminal. The editor did not run, the error ends
/// agendr, and `main` restores the terminal. The first value is the edit. The second value is the
/// error of a failed take-back, so that the edited text stays and agendr runs on.
async fn run_editor(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    session: &mut Session,
    signals: &mut QuitSignals,
    request: &EditorRequest,
) -> Result<(Result<String, EditorError>, Option<std::io::Error>)> {
    // The editor holds this thread until it exits. The other worker threads of the runtime
    // run on. The loop does not read the signals, so a Ctrl-C in the editor does nothing.
    // If the take-back fails, the session stays active, and the next draw paints every cell.
    // Then `restore` or the drop of the session ends raw mode.
    let lent = tokio::task::block_in_place(|| {
        session.lend_keeping(terminal, None, || {
            editor::edit_text(&request.text, request.multi_line)
        })
    });
    let (result, take_back) = keep_lent_value(lent)?;
    if take_back.is_some() {
        repaint_on_next_draw(terminal);
    }
    signals.discard_pending().await;
    Ok((result, take_back))
}

/// Keeps the value of a lend after a failed take-back, so that a terminal error does not drop the
/// edited text. A failed release stays an error, because the editor did not run.
fn keep_lent_value<T>(
    lent: Result<T, LendError<T>>,
) -> std::io::Result<(T, Option<std::io::Error>)> {
    match lent {
        Ok(value) => Ok((value, None)),
        Err(LendError {
            error,
            value: Some(value),
        }) => Ok((value, Some(error))),
        Err(LendError { error, value: None }) => Err(error),
    }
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
    /// The time after an edit in which a signal still belongs to the edit. The signal driver
    /// of tokio can deliver a signal a moment after the editor exits.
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
            app.handle_pointer(pointer_cancel_from_focus_loss());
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
    let range_before = app.view_range();
    let action =
        app.handle_pointer_with_hit_test(pointer_event_from_crossterm(mouse), calendar_geometry);
    // A drag gives a normal action. The event changes only after the worker accepts the
    // update request.
    let command = action.and_then(|action| {
        app.cancel_drag_session();
        app.execute_action(action)
    });
    // A click on a Month padding cell can move the grid to another month.
    command.or_else(|| app.range_request_after_change(range_before))
}

/// Applies a worker update. If the backend comes back, asks for the visible range.
fn apply_update(
    app: &mut App,
    commands: &mpsc::UnboundedSender<WorkerCommand>,
    update: WorkerUpdate,
) {
    let recovered = matches!(update, WorkerUpdate::BackendState(BackendState::Connected))
        && !matches!(app.backend.state, BackendState::Connected);
    app.apply_update(update);
    if recovered {
        commands.send_or_drop(WorkerCommand::RefreshRange(app.visible_range_request()));
    }
}

#[cfg(test)]
mod tests {
    use super::{Wake, WorkerUpdate, keep_lent_value, next_wake};
    use crossterm::event::{Event, KeyCode, KeyEvent};
    use std::{future::pending, io};
    use tokio::sync::mpsc;
    use tuilibr::terminal::LendError;

    #[test]
    fn a_failed_take_back_keeps_the_edited_text_and_gives_the_error() {
        let lent = Err(LendError {
            error: io::Error::other("no terminal"),
            value: Some("edited text"),
        });
        let (value, take_back) = keep_lent_value(lent).unwrap();
        assert_eq!(value, "edited text");
        assert_eq!(take_back.unwrap().to_string(), "no terminal");
    }

    #[test]
    fn a_failed_release_stays_an_error_because_the_editor_did_not_run() {
        let lent = Err(LendError::<&str> {
            error: io::Error::other("no release"),
            value: None,
        });
        assert_eq!(keep_lent_value(lent).unwrap_err().to_string(), "no release");
    }

    #[test]
    fn a_lend_with_a_take_back_gives_the_value_without_an_error() {
        let (value, take_back) = keep_lent_value(Ok::<_, LendError<&str>>("edited text")).unwrap();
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
            sender.send(WorkerUpdate::CalendarSaving).unwrap();
            let mut events =
                futures_util::stream::iter([Ok(Event::Key(KeyEvent::from(KeyCode::Tab)))]);
            let wake = next_wake(&mut events, &mut updates, pending::<()>(), pending()).await;
            assert!(matches!(wake, Wake::Update(WorkerUpdate::CalendarSaving)));
        }
    }
}
