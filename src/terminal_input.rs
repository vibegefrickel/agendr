//! The translation from Crossterm events to input types.
//!
//! The app state receives only `input::PointerEvent`. It never sees a Crossterm type.

use crate::input::{PointerAction, PointerButton, PointerEvent, PointerPosition};
use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};

/// Converts one Crossterm mouse event into a provider-neutral pointer event.
///
/// A sideways wheel step gives no event, because no view scrolls sideways.
pub const fn pointer_event_from_crossterm(event: MouseEvent) -> Option<PointerEvent> {
    let position = Some(PointerPosition {
        x: event.column,
        y: event.row,
    });
    let (button, action) = match event.kind {
        MouseEventKind::Down(button) => (Some(pointer_button(button)), PointerAction::Press),
        MouseEventKind::Up(button) => (Some(pointer_button(button)), PointerAction::Release),
        MouseEventKind::Drag(button) => (Some(pointer_button(button)), PointerAction::Move),
        MouseEventKind::Moved => (None, PointerAction::Move),
        MouseEventKind::ScrollDown => (None, PointerAction::Scroll { delta_y: 1 }),
        MouseEventKind::ScrollUp => (None, PointerAction::Scroll { delta_y: -1 }),
        MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => return None,
    };
    Some(PointerEvent {
        position,
        button,
        action,
    })
}

const fn pointer_button(button: MouseButton) -> PointerButton {
    match button {
        MouseButton::Left => PointerButton::Primary,
        MouseButton::Right => PointerButton::Secondary,
        MouseButton::Middle => PointerButton::Middle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::KeyModifiers;

    fn mouse(kind: MouseEventKind) -> MouseEvent {
        MouseEvent {
            kind,
            column: 41,
            row: 17,
            modifiers: KeyModifiers::NONE,
        }
    }

    fn pointer_event(button: Option<PointerButton>, action: PointerAction) -> PointerEvent {
        PointerEvent {
            position: Some(PointerPosition { x: 41, y: 17 }),
            button,
            action,
        }
    }

    #[test]
    fn converts_pointer_motion_and_preserves_coordinates() {
        assert_eq!(
            pointer_event_from_crossterm(mouse(MouseEventKind::Moved)),
            Some(pointer_event(None, PointerAction::Move))
        );
    }

    #[test]
    fn converts_button_press() {
        assert_eq!(
            pointer_event_from_crossterm(mouse(MouseEventKind::Down(MouseButton::Left))),
            Some(pointer_event(
                Some(PointerButton::Primary),
                PointerAction::Press
            ))
        );
    }

    #[test]
    fn converts_button_release() {
        assert_eq!(
            pointer_event_from_crossterm(mouse(MouseEventKind::Up(MouseButton::Right))),
            Some(pointer_event(
                Some(PointerButton::Secondary),
                PointerAction::Release
            ))
        );
    }

    #[test]
    fn maps_each_crossterm_button_to_its_neutral_button() {
        for (button, expected) in [
            (MouseButton::Left, PointerButton::Primary),
            (MouseButton::Right, PointerButton::Secondary),
            (MouseButton::Middle, PointerButton::Middle),
        ] {
            let event = pointer_event_from_crossterm(mouse(MouseEventKind::Down(button)));
            assert_eq!(event.unwrap().button, Some(expected), "{button:?}");
        }
    }

    #[test]
    fn converts_a_drag_to_a_move_that_keeps_the_held_button() {
        assert_eq!(
            pointer_event_from_crossterm(mouse(MouseEventKind::Drag(MouseButton::Middle))),
            Some(pointer_event(
                Some(PointerButton::Middle),
                PointerAction::Move
            ))
        );
    }

    #[test]
    fn converts_each_vertical_wheel_direction_to_a_unit_scroll_without_a_button() {
        for (kind, delta_y) in [
            (MouseEventKind::ScrollDown, 1),
            (MouseEventKind::ScrollUp, -1),
        ] {
            assert_eq!(
                pointer_event_from_crossterm(mouse(kind)),
                Some(pointer_event(None, PointerAction::Scroll { delta_y })),
                "{kind:?}"
            );
        }
    }

    #[test]
    fn a_sideways_wheel_step_gives_no_pointer_event() {
        for kind in [MouseEventKind::ScrollLeft, MouseEventKind::ScrollRight] {
            assert_eq!(pointer_event_from_crossterm(mouse(kind)), None, "{kind:?}");
        }
    }

    #[test]
    fn keeps_the_terminal_corner_coordinates_unchanged() {
        for (column, row) in [(0, 0), (u16::MAX, u16::MAX)] {
            let event = pointer_event_from_crossterm(MouseEvent {
                kind: MouseEventKind::Moved,
                column,
                row,
                modifiers: KeyModifiers::SHIFT | KeyModifiers::ALT,
            });
            assert_eq!(
                event.unwrap().position,
                Some(PointerPosition { x: column, y: row })
            );
        }
    }
}
