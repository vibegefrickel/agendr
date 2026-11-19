//! The two panes of the Calendar Manager: the calendar list at the left and the details of the
//! selected calendar at the right, with the list rows of one frame.

use crate::model::CalendarInfo;
use ratatui::{
    layout::Rect,
    widgets::{Block, Padding},
};
use tuilibr::frame::{pane_inner, split_boxed};

/// One row of the calendar list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CalendarListLine {
    /// The empty row between two accounts.
    Gap,
    /// The heading of the account of the calendar at this index.
    Account(usize),
    /// The calendar at this index of the snapshot.
    Calendar(usize),
}

/// The boxes, the inner areas and the list rows of the Calendar Manager. The draw and the
/// mouse read the same values.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CalendarManagerLayout {
    /// The box of the calendar list.
    pub(crate) list_box: Rect,
    /// The box of the calendar details.
    pub(crate) details_box: Rect,
    /// The area inside the list box and its padding.
    pub(crate) list: Rect,
    /// The area inside the details box and its padding.
    pub(crate) details: Rect,
    /// Every row of the list, the account headings included.
    pub(crate) lines: Vec<CalendarListLine>,
    /// The first visible row of `lines`. It keeps the selected calendar on the screen.
    pub(crate) scroll: usize,
}

impl CalendarManagerLayout {
    /// Splits `body` into the two pane boxes of tuilibr and scrolls the list to `selected`.
    pub(crate) fn new(body: Rect, calendars: &[CalendarInfo], selected: usize) -> Self {
        let (list_box, details_box) = split_boxed(body, true);
        let list = pane_text_area(list_box);
        let details = pane_text_area(details_box);
        let lines = list_lines(calendars);
        let selected_line = lines
            .iter()
            .position(|line| *line == CalendarListLine::Calendar(selected))
            .unwrap_or(0);
        // Every line is one row, so the scroll brings the selected line to the last visible
        // row at most.
        let scroll = selected_line.saturating_sub(usize::from(list.height.saturating_sub(1)));
        Self {
            list_box,
            details_box,
            list,
            details,
            lines,
            scroll,
        }
    }

    /// Gives the visible rows of the list, each with its screen row.
    pub(crate) fn visible_lines(&self) -> impl Iterator<Item = (CalendarListLine, Rect)> + '_ {
        let list = self.list;
        self.lines
            .iter()
            .skip(self.scroll)
            .zip(list.y..list.bottom())
            .map(move |(line, y)| (*line, Rect::new(list.x, y, list.width, 1)))
    }

    /// Gives the screen row of each visible calendar, so that a click selects that calendar.
    pub(crate) fn calendar_rows(&self) -> impl Iterator<Item = (usize, Rect)> + '_ {
        self.visible_lines().filter_map(|(line, row)| match line {
            CalendarListLine::Calendar(index) => Some((index, row)),
            CalendarListLine::Gap | CalendarListLine::Account(_) => None,
        })
    }
}

/// Gives the text area of a pane box: inside the border of `tuilibr::frame::pane_box`, with
/// one column of padding at each side.
fn pane_text_area(pane_box: Rect) -> Rect {
    Block::new()
        .padding(Padding::horizontal(1))
        .inner(pane_inner(pane_box))
}

/// Groups the calendars by account, as the snapshot orders them. An empty row separates two
/// accounts.
fn list_lines(calendars: &[CalendarInfo]) -> Vec<CalendarListLine> {
    let mut lines = Vec::new();
    let mut last_account = None::<&str>;
    for (index, calendar) in calendars.iter().enumerate() {
        if last_account != Some(calendar.account.as_str()) {
            if last_account.is_some() {
                lines.push(CalendarListLine::Gap);
            }
            lines.push(CalendarListLine::Account(index));
            last_account = Some(&calendar.account);
        }
        lines.push(CalendarListLine::Calendar(index));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gives a calendar of `account` with the ID `id`.
    fn calendar(id: &str, account: &str) -> CalendarInfo {
        CalendarInfo {
            id: id.into(),
            source_id: String::new(),
            permissions: crate::model::CalendarPermissions::default(),
            title: id.into(),
            account: account.into(),
            provider: String::new(),
            color: "#5E9EFF".into(),
            is_writable: true,
            enabled: true,
            is_default: false,
        }
    }

    #[test]
    fn the_list_groups_the_calendars_by_account() {
        let calendars = [
            calendar("a", "Work"),
            calendar("b", "Work"),
            calendar("c", "Home"),
        ];
        let layout = CalendarManagerLayout::new(Rect::new(0, 0, 120, 39), &calendars, 0);
        assert_eq!(
            layout.lines,
            [
                CalendarListLine::Account(0),
                CalendarListLine::Calendar(0),
                CalendarListLine::Calendar(1),
                CalendarListLine::Gap,
                CalendarListLine::Account(2),
                CalendarListLine::Calendar(2),
            ]
        );
        assert_eq!(
            layout.calendar_rows().collect::<Vec<_>>(),
            [
                (0, Rect::new(2, 2, 32, 1)),
                (1, Rect::new(2, 3, 32, 1)),
                (2, Rect::new(2, 6, 32, 1)),
            ]
        );
    }

    #[test]
    fn the_panes_are_the_tuilibr_boxes_and_their_inner_areas() {
        let layout = CalendarManagerLayout::new(Rect::new(0, 0, 120, 39), &[], 0);
        assert_eq!(layout.list_box, Rect::new(0, 0, 36, 39));
        assert_eq!(layout.details_box, Rect::new(36, 0, 84, 39));
        assert_eq!(layout.list, Rect::new(2, 1, 32, 37));
        assert_eq!(layout.details, Rect::new(38, 1, 80, 37));
    }

    #[test]
    fn the_list_scrolls_until_the_selected_calendar_is_on_the_last_row() {
        let calendars = (0..10)
            .map(|index| calendar(&index.to_string(), "Work"))
            .collect::<Vec<_>>();
        // Four inner rows show the heading and three calendars.
        let body = Rect::new(0, 0, 80, 6);
        assert_eq!(CalendarManagerLayout::new(body, &calendars, 2).scroll, 0);
        let layout = CalendarManagerLayout::new(body, &calendars, 9);
        assert_eq!(layout.scroll, 7);
        assert_eq!(
            layout
                .calendar_rows()
                .map(|(index, _)| index)
                .collect::<Vec<_>>(),
            [6, 7, 8, 9]
        );
    }
}
