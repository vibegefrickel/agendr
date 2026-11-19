//! The redraw cycle: draw, then wait for input, a worker update or the tick.

use agendr::{
    app::{App, AppCommand, EditorRequest, WorkerCommand, WorkerUpdate},
    backend::BackendState,
    channel::SendOrDrop as _,
    external_editor::{self, EditorError},
    hit_test::CalendarHitGeometry,
    terminal_input::{pointer_cancel_from_focus_loss, pointer_event_from_crossterm},
    ui,
};
use anyhow::Result;
use crossterm::event::{Event, EventStream, MouseEvent};
use futures_util::StreamExt;
use ratatui::{Terminal, backend::CrosstermBackend, layout::Rect};
use std::{io::Stdout, time::Duration};
use tokio::{
    signal::unix::{Signal, SignalKind, signal},
    sync::mpsc,
};
use tuilibr::terminal::{Session, repaint_on_next_draw};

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
        terminal.draw(|frame| ui::draw_view(frame, app, &view))?;
        let calendar_geometry = ui::calendar_hit_geometry_of(app, &view);
        tokio::select! {
            maybe_event = events.next() => {
                let Some(event) = maybe_event else { break };
                // The key path and the pointer path leave the UI through one dispatch.
                if let Some(command) = handle_event(app, &event?, calendar_geometry.as_ref()) {
                    commands.send_or_drop(app.dispatch(command));
                }
            }
            Some(update) = updates.recv() => apply_update(app, commands, update),
            _ = redraw.tick() => {},
            () = signals.received() => app.should_quit = true,
        }
        if let Some(request) = app.take_editor_request() {
            // The poll thread of the stream reads the terminal and takes the keys from the
            // editor. A new stream starts after the edit.
            drop(events);
            let result = run_editor(terminal, session, &mut signals, &request).await?;
            events = EventStream::new();
            // The worker updates of the edit wait in the channel. The next turns apply them.
            app.apply_editor_result(result);
        }
        if app.should_quit {
            break;
        }
    }
    Ok(())
}

/// Gives the terminal to the external editor for one text and takes it back.
///
/// The outer error is a failed suspend or resume. It ends agendr, and `main` restores the
/// terminal. The inner result is the edit.
async fn run_editor(
    terminal: &mut Terminal<CrosstermBackend<Stdout>>,
    session: &mut Session,
    signals: &mut QuitSignals,
    request: &EditorRequest,
) -> Result<Result<String, EditorError>> {
    session.suspend()?;
    // The editor holds this thread until it exits. The other worker threads of the runtime
    // run on. The loop does not read the signals, so a Ctrl-C in the editor does nothing.
    let result = tokio::task::block_in_place(|| {
        external_editor::edit_text(&request.text, request.multi_line)
    });
    if let Err(error) = session.resume() {
        // A failed resume can leave raw mode on, and `restore` then does nothing.
        #[expect(
            clippy::let_underscore_must_use,
            reason = "the resume error matters more than a failed raw mode reset"
        )]
        let _ = crossterm::terminal::disable_raw_mode();
        return Err(error.into());
    }
    repaint_on_next_draw(terminal);
    signals.discard_pending().await;
    Ok(result)
}

/// SIGINT and SIGQUIT of the whole session. Outside the editor, they end agendr like `q`.
///
/// A tokio signal stream replaces the default action of its signal. `suspend` ends the raw mode,
/// so the terminal sends `Ctrl-C` and `Ctrl-\` as signals to agendr and to the editor. The loop
/// does not read the streams while the editor runs, and it drops these signals after the edit.
/// In raw mode, `Ctrl-C` is a key and sends no signal.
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
