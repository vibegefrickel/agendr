//! carl: a keyboard-first macOS calendar client for the terminal. See README.md and AGENTS.md.
//!
//! The library holds the application; `main.rs` is the terminal loop and the command line.

// The binary reads terminal events as a stream; the library itself needs no futures adapter.
use futures_util as _;
// The binary installs the log subscriber. The library only sends events.
use tracing_subscriber as _;

pub mod app;
pub mod backend;
pub mod cache;
pub mod channel;
pub mod config;
pub mod hit_test;
pub mod input;
pub mod layout;
pub mod model;
pub mod quick_add;
pub mod range;
pub mod terminal_input;
pub mod ui;
