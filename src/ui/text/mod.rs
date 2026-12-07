//! The text helpers of the renderers: widths, popup sizes, shared widgets and times.

mod hyphen;
mod time;
mod widgets;
mod width;

pub(super) use time::{hour_text, iso_week_of_row, time_text};
pub(super) use tuilibr::frame::{display_width, truncate_width};
pub(super) use widgets::{
    TOO_SMALL_HINT, detail_line, dialog_share, draw_empty, draw_selected_input, form_label,
    form_value, input_view, label_style, value_style,
};
pub(super) use width::{fit_label_lines, fit_timeline_label, wrap_words};

#[cfg(test)]
mod tests;
