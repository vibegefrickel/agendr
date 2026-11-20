//! agendr: a keyboard-first macOS calendar client for the terminal. See README.md and AGENTS.md.
//!
//! The library holds the application. `main.rs` is the terminal loop and the command line.

pub mod app;
pub mod backend;
pub mod cache;
pub mod channel;
pub mod config;
pub mod folders;
pub mod hit_test;
pub mod input;
pub mod insert_line;
pub mod layout;
pub mod model;
pub mod range;
pub mod terminal_input;
#[cfg(test)]
mod test_time;
pub mod ui;
