//! The redraw cycle: draw, then wait for input, a worker update or the tick.

use crate::terminal_session::TerminalSession;
use agendr::{
    app::{App, AppCommand, WorkerCommand, WorkerUpdate},
    backend::BackendState,
    channel::SendOrDrop as _,
    hit_test::CalendarHitGeometry,
    terminal_input::{pointer_cancel_from_focus_loss, pointer_event_from_crossterm},
    ui,
};
use anyhow::Result;
use crossterm::event::{Event, EventStream, MouseEvent};
use futures_util::StreamExt;
use ratatui::layout::Rect;
use tokio::sync::mpsc;

/// Owns the redraw cycle until the user quits or the input stream ends.
pub(crate) async fn run(
    app: &mut App,
    terminal: &mut TerminalSession,
    commands: &mpsc::UnboundedSender<WorkerCommand>,
    mut updates: mpsc::UnboundedReceiver<WorkerUpdate>,
) -> Result<()> {
    let mut events = EventStream::new();
    // Input and worker updates wake the loop at once. The tick of 1 s only moves the
    // relative-time labels forward and expires the status messages.
    let mut redraw = tokio::time::interval(std::time::Duration::from_secs(1));

    loop {
        let size = terminal.terminal.size()?;
        let area = Rect::new(0, 0, size.width, size.height);
        // A resize can zoom in to a level that fits, and that level shows another range.
        // The sync, the draw and the hit geometry of this frame share one `FrameView`.
        let (command, view) = ui::sync_timeline_viewport(app, area);
        if let Some(command) = command {
            commands.send_or_drop(app.dispatch(command));
        }
        terminal
            .terminal
            .draw(|frame| ui::draw_view(frame, app, &view))?;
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
        }
        if app.should_quit {
            break;
        }
    }
    Ok(())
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
    // A drag gives a normal action. The event changes only when the worker confirms the
    // update request.
    let command = action.and_then(|action| {
        app.cancel_drag_session();
        app.execute_action(action)
    });
    // A click on a Month padding cell can move the grid to another month.
    command.or_else(|| app.range_request_after_change(range_before))
}

/// Applies a worker update and asks for the visible range when the backend comes back.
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
