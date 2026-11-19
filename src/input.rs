//! The provider-neutral input types that the app state reads.
//!
//! Terminal adapters translate their native input into these values. A pointer event holds only
//! the position, the button and the action. The drag logic lives in the app.

/// A terminal cell that the pointer covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerPosition {
    /// The column of the cell, counted from the left edge.
    pub x: u16,
    /// The row of the cell, counted from the top edge.
    pub y: u16,
}

/// The mouse button of a pointer event.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerButton {
    /// The main button, normally the left one.
    Primary,
    /// The context button, normally the right one.
    Secondary,
    /// The wheel button.
    Middle,
}

/// What the pointer did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerAction {
    /// The pointer moved. A held button makes this a drag.
    Move,
    /// A button went down.
    Press,
    /// A button came up.
    Release,
    /// The terminal lost focus, so the drag in progress ends.
    Cancel,
    /// A wheel scroll. A positive `delta_y` means down.
    Scroll {
        /// The horizontal step. A positive value means right.
        delta_x: i16,
        /// The vertical step. A positive value means down.
        delta_y: i16,
    },
}

/// One pointer event without any terminal-library type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PointerEvent {
    /// A focus loss has no terminal coordinate.
    pub position: Option<PointerPosition>,
    /// The button of the event. A move and a scroll can have none.
    pub button: Option<PointerButton>,
    /// What the pointer did.
    pub action: PointerAction,
}

impl PointerEvent {
    /// Builds the event that ends a drag in progress.
    pub const fn cancel() -> Self {
        Self {
            position: None,
            button: None,
            action: PointerAction::Cancel,
        }
    }
}
