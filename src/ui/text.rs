//! The text helpers of the renderers: widths, popup sizes, shared widgets and times.

mod hyphen;
mod time;
mod widgets;
mod width;

pub(super) use time::{hour_text, iso_week_of_row, time_text};
pub(super) use widgets::{
    DIALOG_FRAME, TOO_SMALL_HINT, content_block, detail_line, dialog_share, draw_empty,
    draw_selected_input, form_label, form_value, input_view,
};
pub(super) use width::{
    display_width, fit_label_lines, fit_timeline_label, truncate_display_width, wrap_words,
};

#[cfg(test)]
mod tests;
