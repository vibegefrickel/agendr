//! The calendar of a new event: the macOS default, or the first calendar that takes new events.

use super::App;
use crate::model::CalendarInfo;

impl App {
    /// Picks the calendar for a new event, so that every create path agrees.
    pub fn default_calendar(&self) -> Option<&CalendarInfo> {
        let mut writable = self
            .snapshot
            .calendars
            .iter()
            .filter(|calendar| calendar.is_writable);
        writable
            .clone()
            .find(|calendar| calendar.is_default)
            .or_else(|| writable.next())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::Modal;
    use crate::config::Config;
    use crate::model::{CalendarPermissions, Snapshot};

    fn calendar(id: &str, is_writable: bool, is_default: bool) -> CalendarInfo {
        CalendarInfo {
            id: id.into(),
            source_id: String::new(),
            permissions: CalendarPermissions {
                can_create_events: is_writable,
                ..CalendarPermissions::default()
            },
            title: id.into(),
            account: String::new(),
            provider: String::new(),
            color: "#fff".into(),
            is_writable,
            enabled: true,
            is_default,
        }
    }

    fn app_with(calendars: Vec<CalendarInfo>) -> App {
        let snapshot = Snapshot {
            calendars,
            ..Snapshot::default()
        };
        App::new(Config::default(), snapshot)
    }

    fn id_of(app: &App) -> Option<&str> {
        app.default_calendar().map(|calendar| calendar.id.as_str())
    }

    #[test]
    fn a_writable_default_calendar_wins_over_the_first_writable_one() {
        let app = app_with(vec![
            calendar("first", true, false),
            calendar("default", true, true),
        ]);
        assert_eq!(id_of(&app), Some("default"));
    }

    #[test]
    fn a_read_only_default_falls_back_to_the_first_writable_calendar() {
        let app = app_with(vec![
            calendar("locked", false, true),
            calendar("first", true, false),
            calendar("second", true, false),
        ]);
        assert_eq!(id_of(&app), Some("first"));
    }

    #[test]
    fn without_a_default_the_first_writable_calendar_wins() {
        let app = app_with(vec![
            calendar("locked", false, false),
            calendar("first", true, false),
        ]);
        assert_eq!(id_of(&app), Some("first"));
        assert_eq!(
            id_of(&app_with(vec![calendar("locked", false, false)])),
            None
        );
    }

    #[test]
    fn the_create_form_opens_in_the_default_calendar() {
        let mut app = app_with(vec![
            calendar("first", true, false),
            calendar("default", true, true),
        ]);
        app.begin_new_form();
        let form = app.event_form().unwrap();
        assert_eq!(form.calendar_index, 1);
    }

    #[test]
    fn the_insert_line_without_a_name_uses_the_default_calendar() {
        let mut app = app_with(vec![
            calendar("first", true, false),
            calendar("default", true, true),
        ]);
        app.enter_modal(Modal::InsertLine("10:00 Lunch".into()));
        let draft = app.insert_line_preview().draft.unwrap();
        assert_eq!(draft.calendar_id, "default");
    }
}
