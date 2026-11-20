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
use crossterm::{
    event::{Event, EventStream, MouseEvent},
    execute, queue,
    terminal::{BeginSynchronizedUpdate, EndSynchronizedUpdate},
};
use futures_util::{Stream, StreamExt};
use ratatui::{Frame, Terminal, backend::CrosstermBackend, layout::Rect};
use std::{
    io::{Stdout, Write},
    time::Duration,
};
use tokio::{
    signal::unix::{Signal, SignalKind, signal},
    sync::mpsc,
};
use tuilibr::{
    terminal::{Session, repaint_on_next_draw},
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
        draw_frame(terminal, |frame| ui::draw_view(frame, app, &view))?;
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

/// Draws one frame between the marks of a synchronized update (DEC mode 2026). The terminal
/// shows the frame only when it is complete, and a reader of the output can find the frame end.
fn draw_frame<W: Write>(
    terminal: &mut Terminal<CrosstermBackend<W>>,
    render: impl FnOnce(&mut Frame<'_>),
) -> std::io::Result<()> {
    queue!(terminal.backend_mut(), BeginSynchronizedUpdate)?;
    // A failed draw also ends the update, else the terminal holds the old screen.
    let drawn = terminal.draw(render).map(drop);
    let ended = execute!(terminal.backend_mut(), EndSynchronizedUpdate);
    drawn?;
    ended
}

/// The end mark of a synchronized update, as `EndSynchronizedUpdate` writes it.
const END_SYNCHRONIZED_UPDATE: &[u8] = b"\x1b[?2026l";

/// Ends an open synchronized update on a panic of the UI thread, before the hook that was in
/// place gives the terminal back. Else a terminal with mode 2026 holds the old screen, and the
/// panic message stays hidden. Install it after `install_panic_hook_with`.
pub(crate) fn end_update_on_panic() {
    end_update_on_panic_with(|bytes| {
        let mut stdout = std::io::stdout();
        #[expect(
            clippy::let_underscore_must_use,
            reason = "the terminal is in a panic, a failed write cannot be reported"
        )]
        let _ = stdout.write_all(bytes).and_then(|()| stdout.flush());
    });
}

/// `end_update_on_panic` with `write` for the output, so that a test can read it.
fn end_update_on_panic_with(write: impl Fn(&[u8]) + Send + Sync + 'static) {
    let ui_thread = std::thread::current().id();
    let release = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if std::thread::current().id() == ui_thread {
            write(END_SYNCHRONIZED_UPDATE);
        }
        release(info);
    }));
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
    let result =
        tokio::task::block_in_place(|| editor::edit_text(&request.text, request.multi_line));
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

#[cfg(test)]
mod tests {
    use super::{Wake, WorkerUpdate, draw_frame, end_update_on_panic_with, next_wake};
    use crossterm::event::{Event, KeyCode, KeyEvent};
    use ratatui::{Terminal, TerminalOptions, Viewport, backend::CrosstermBackend, layout::Rect};
    use std::{
        future::pending,
        io::Write,
        sync::{Arc, Mutex},
    };
    use tokio::sync::mpsc;

    /// A terminal output that fails at the first write after the start mark of an update.
    struct LostAfterStart {
        output: Vec<u8>,
        failed: bool,
    }

    impl Write for LostAfterStart {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            if !self.failed && self.output.ends_with(b"\x1b[?2026h") {
                self.failed = true;
                return Err(std::io::Error::other("the terminal is gone"));
            }
            self.output.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_failed_draw_still_ends_the_synchronized_update() {
        let options = TerminalOptions {
            viewport: Viewport::Fixed(Rect::new(0, 0, 12, 1)),
        };
        let mut writer = LostAfterStart {
            output: Vec::new(),
            failed: false,
        };
        let mut terminal =
            Terminal::with_options(CrosstermBackend::new(&mut writer), options).unwrap();
        let result = draw_frame(&mut terminal, |frame| {
            frame.render_widget("Architecture", frame.area());
        });
        drop(terminal);
        assert!(result.is_err());
        let output = String::from_utf8_lossy(&writer.output);
        assert!(output.ends_with("\x1b[?2026l"), "{output:?}");
    }

    #[test]
    fn a_panic_ends_the_synchronized_update_before_the_terminal_release() {
        let output = Arc::new(Mutex::new(Vec::new()));
        let test_thread = std::thread::current().id();
        let release = Arc::clone(&output);
        std::panic::set_hook(Box::new(move |_| {
            if std::thread::current().id() == test_thread {
                release.lock().unwrap().extend_from_slice(b"release");
            }
        }));
        let end = Arc::clone(&output);
        end_update_on_panic_with(move |bytes| end.lock().unwrap().extend_from_slice(bytes));
        let panicked = std::panic::catch_unwind(|| panic!("a render fails"));
        drop(std::panic::take_hook());
        assert!(panicked.is_err());
        assert_eq!(output.lock().unwrap().as_slice(), b"\x1b[?2026lrelease");
    }

    #[test]
    fn a_frame_comes_between_the_marks_of_a_synchronized_update() {
        let options = TerminalOptions {
            viewport: Viewport::Fixed(Rect::new(0, 0, 12, 1)),
        };
        let mut output = Vec::new();
        let mut terminal =
            Terminal::with_options(CrosstermBackend::new(&mut output), options).unwrap();
        draw_frame(&mut terminal, |frame| {
            frame.render_widget("Architecture", frame.area());
        })
        .unwrap();
        // The drop of the terminal shows the cursor after the frame.
        drop(terminal);
        let output = String::from_utf8_lossy(&output);
        let begin = output.find("\x1b[?2026h");
        let text = output.find("Architecture");
        let end = output.find("\x1b[?2026l");
        assert_eq!(begin, Some(0), "{output:?}");
        assert!(text.is_some() && end > text, "{output:?}");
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
