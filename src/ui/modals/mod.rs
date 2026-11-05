//! The overlays that cover the calendar views.

mod confirm;
mod date_jump;
mod details;
mod form;
mod help;
mod insert_line;
mod query_lists;
mod quick_add;

pub(super) use confirm::{draw_delete, draw_discard_confirm, draw_recurring_scope};
pub(super) use date_jump::draw_date_jump;
pub(super) use details::{details_scroll_limit, draw_details};
pub(super) use form::draw_form;
pub(super) use help::{draw_help, help_scroll_limit};
pub(super) use insert_line::draw_insert_line;
pub(super) use query_lists::{draw_palette, draw_search};
pub(super) use quick_add::draw_quick_add;

use super::theme::{heading_style, palette};
use ratatui::{
    style::Style,
    text::{Line, Span},
};

/// Builds a prompt line: the bold prefix, the typed text and the block cursor.
fn prompt_line(prefix: &'static str, text: &str) -> Line<'static> {
    Line::from(vec![
        Span::styled(prefix, heading_style()),
        Span::styled(text.to_owned(), Style::default().fg(palette().text)),
        Span::styled("█", Style::default().fg(palette().accent)),
    ])
}
