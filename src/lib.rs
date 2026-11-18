//! agendr: a keyboard-first macOS calendar client for the terminal. See README.md and AGENTS.md.
//!
//! The library holds the application. `main.rs` is the terminal loop and the command line.

// The binary reads terminal events as a stream. The library itself needs no futures adapter.
use futures_util as _;
// The binary installs the log subscriber. The library only sends events.
use tracing_subscriber as _;
// The binary parses the command line. The library has no arguments.
use clap as _;
// The snapshot tests live in the binary (`src/cli/`) and in `tests/`, not in the library.
#[cfg(test)]
use insta as _;

pub mod app;
pub mod backend;
pub mod cache;
pub mod channel;
pub mod config;
pub mod external_editor;
pub mod hit_test;
pub mod input;
pub mod insert_line;
pub mod layout;
pub mod model;
pub mod range;
pub mod terminal_input;
pub mod text_field;
pub mod ui;
