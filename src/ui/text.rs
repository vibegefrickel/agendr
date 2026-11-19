//! The text helpers of the renderers: widths, popups, shared widgets and times.

mod hyphen;
mod input;
mod popup;
mod time;
mod widgets;
mod width;

pub(super) use input::{InputRow, set_cursor};
pub(super) use popup::{centered, centered_fixed, fit_into, popup_block, popup_padding};
pub(super) use time::{format_alarm, hour_text, iso_week_of_row, time_text};
pub(super) use widgets::{
    TOO_SMALL_HINT, bordered_content_block, content_block, detail_line, detail_lines, draw_empty,
    form_label, form_value,
};
pub(super) use width::{
    display_width, fit_label_lines, fit_timeline_label, tail_display_width, truncate_display_width,
    wrap_words,
};

#[cfg(test)]
mod tests;
