//! The omnibox: the last row of the screen, under the status bar, as the command line of vim.
//! It shows one thing at a time, in this order:
//! - the question of the top modal
//! - the typed line of the top modal: the insert line, the date jump, the search or the command line
//! - the notice or the error
//! - else an empty row

use super::super::modals::{COMMAND_KEY, SEARCH_KEY};
use crate::app::{App, COMMANDS, Modal, Question, VisibleStatus};
use crate::model::local_time::start_of_day;
use ratatui::{Frame, layout::Rect, text::Span, widgets::Clear};
use tuilibr::cells::to_u16;
use tuilibr::frame::{
    OmniboxView, Tone, command_candidates, display_width, draw_omnibox, text_field_width,
};
use tuilibr::text_field::TextField;
use tuilibr::time::bar_date;

/// The prompt of the insert line: the line adds an event.
const INSERT_LINE_PROMPT: &str = "+";

/// The prompt of the date jump. The prompt names the line, because `gd` is no word.
const DATE_JUMP_PROMPT: &str = "Go to date: ";

/// The forms that the date jump accepts, at the right edge of its line.
const DATE_JUMP_FORMATS: &str = "YYYY-MM-DD · DD.MM.YYYY · today · tomorrow";

/// The columns that the typed text keeps at the least. A right text that leaves fewer columns
/// gives way, so that a narrow row still shows the text and the cursor.
const MIN_TEXT_COLUMNS: usize = 12;

/// The typed line of the top modal.
#[derive(Debug)]
struct TypedLine<'a> {
    /// The prompt before the field. It is the key that opens the line, where one exists.
    prompt: &'static str,
    /// The field with the typed text.
    field: &'a TextField,
    /// The dim text at the right edge, for example the count of the search results.
    right: Option<String>,
}

/// Draws the omnibox row. The terminal cursor goes to the typed line.
pub(in crate::ui) fn draw_omnibox_row(frame: &mut Frame<'_>, app: &App, area: Rect) {
    // The texts change length often. The clear removes the glyphs of a longer text.
    frame.render_widget(Clear, area);
    let question = app.question();
    let typed = typed_line(app, area.width);
    if let Some(view) = omnibox_view(question.as_ref(), typed.as_ref(), app.visible_message()) {
        draw_omnibox(frame, area, &view);
    }
}

/// Gives the columns of the typed text in the omnibox row, so that the viewport sync scrolls
/// it. It gives nothing when the top modal types no line.
pub(in crate::ui) fn omnibox_input_width(app: &App, area: Rect) -> Option<usize> {
    typed_line(app, area.width).map(|line| text_columns(&line, area.width))
}

/// Gives the columns of the typed text in a row of `width` columns. It is the same split as
/// `draw_omnibox`: one column of right padding, then the right text and one column of gap,
/// then the prompt and the text.
fn text_columns(line: &TypedLine<'_>, width: u16) -> usize {
    let row = width.saturating_sub(1);
    let right = line
        .right
        .as_deref()
        .map_or(0, |text| to_u16(display_width(text)).min(row));
    let gap = u16::from(right > 0 && right < row);
    let field = Rect::new(0, 0, row.saturating_sub(right).saturating_sub(gap), 1);
    text_field_width(field, &Span::raw(line.prompt))
}

/// Picks the one view of the omnibox: a question first, then a typed line, then the message.
fn omnibox_view<'a>(
    question: Option<&'a Question>,
    typed: Option<&'a TypedLine<'a>>,
    message: Option<VisibleStatus<'a>>,
) -> Option<OmniboxView<'a>> {
    if let Some(question) = question {
        return Some(OmniboxView::Question(question.view()));
    }
    if let Some(line) = typed {
        return Some(OmniboxView::Typed {
            prompt: Span::raw(line.prompt),
            field: line.field,
            right: line.right.as_deref().map(Span::raw),
            cursor: true,
        });
    }
    let (text, tone) = match message? {
        VisibleStatus::Error(text) => (text, Tone::Alert),
        VisibleStatus::Notice(text) => (text, Tone::Note),
    };
    Some(OmniboxView::Status {
        text,
        tone,
        keep_end: false,
    })
}

/// Gives the typed line of the top modal in a row of `width` columns, or nothing when the top
/// modal types no line. The right text gives way when it leaves the text too few columns.
fn typed_line(app: &App, width: u16) -> Option<TypedLine<'_>> {
    let mut line = match app.modal()? {
        Modal::InsertLine(field) => TypedLine {
            prompt: INSERT_LINE_PROMPT,
            field,
            // The line has no date, so the right text names the day of the new event.
            right: start_of_day(&app.clock.zone(), app.active_date).map(|day| bar_date(&day)),
        },
        Modal::DateJump(field) => TypedLine {
            prompt: DATE_JUMP_PROMPT,
            field,
            right: Some(DATE_JUMP_FORMATS.to_owned()),
        },
        Modal::Search(search) => TypedLine {
            prompt: SEARCH_KEY,
            field: &search.query,
            right: Some(format!(
                "{} results",
                app.resolve_search_results(search).len()
            )),
        },
        Modal::Command(field) => TypedLine {
            prompt: COMMAND_KEY,
            field,
            // The names that Tab can reach, so that the line shows the commands without a list.
            right: Some(command_candidates(&COMMANDS, field.text()).join(" "))
                .filter(|names| !names.is_empty()),
        },
        _ => return None,
    };
    if text_columns(&line, width) < MIN_TEXT_COLUMNS {
        line.right = None;
    }
    Some(line)
}

#[cfg(test)]
mod tests;
