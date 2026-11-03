//! The Quick Add input. It parses one line of text into a new event.

use crate::{
    app::{
        App, AppCommand, Modal,
        alarm_editor::AlarmEditorState,
        event_form::{BlankTitle, EditorMode, EventForm},
        history::MutationState,
        recurrence_editor::{RecurrenceEditorState, WeekdayCursor},
        worker::EventMutation,
    },
    model::{
        Availability, EventDraft, EventSpan, EventTimeInput, NamedTimeZone as _, TimeZoneProvenance,
    },
    quick_add::{self, QuickAddContext, QuickAddParseResult, QuickAddStatus},
};
use chrono::Duration;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::BTreeSet;

impl App {
    pub(super) fn begin_quick_add(&mut self) {
        self.mutation_state = MutationState::Idle;
        self.enter_modal(Modal::QuickAdd(String::new()));
    }

    /// Gives the parse result of the open Quick Add input, or of an empty input.
    pub fn quick_add_preview(&self) -> QuickAddParseResult {
        let input = match self.modal() {
            Some(Modal::QuickAdd(input)) => input.as_str(),
            _ => "",
        };
        quick_add::parse(
            input,
            QuickAddContext {
                reference: self.clock.zoned_now(),
                selected_date: self.active_date,
                event: &self.config.event,
                calendars: &self.snapshot.calendars,
            },
        )
    }

    pub(super) fn handle_quick_add(&mut self, key: KeyEvent) -> Option<AppCommand> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            if self.mutation_state == MutationState::Saving {
                return None;
            }
            let parsed = self.quick_add_preview();
            let Some(draft) = parsed.draft else {
                self.set_error(
                    parsed
                        .warnings
                        .first()
                        .cloned()
                        .unwrap_or_else(|| "Quick Add needs more information".into()),
                );
                return None;
            };
            if parsed.status != QuickAddStatus::Ready {
                return None;
            }
            if !self
                .snapshot
                .calendars
                .iter()
                .find(|calendar| calendar.id == draft.calendar_id)
                .is_some_and(|calendar| calendar.permissions.can_create_events)
            {
                self.set_error("Calendar is read-only");
                return None;
            }
            self.mutation_state = MutationState::Saving;
            let event = EventDraft {
                id: None,
                occurrence_id: None,
                occurrence_start: None,
                occurrence_calendar_id: None,
                calendar_id: draft.calendar_id,
                title: draft.title,
                time: draft.time,
                location: draft.location,
                notes: draft.notes,
                url: String::new(),
                time_zone: self.clock.zone().iana_name(),
                availability: Availability::Busy,
                attendees: vec![],
                alarms: draft.alarms,
                recurrence: draft.recurrence,
            };
            return Some(EventMutation::Create { event }.into());
        }
        if key.code == KeyCode::Char('e') && key.modifiers.contains(KeyModifiers::CONTROL) {
            let parsed = self.quick_add_preview();
            let Some(draft) = parsed.draft else {
                self.set_error("Fix Quick Add before editing details");
                return None;
            };
            let calendar_index = self
                .snapshot
                .calendars
                .iter()
                .position(|c| c.id == draft.calendar_id)?;
            let (start, end, all_day) = match draft.time {
                EventTimeInput::Timed { start, end } => (
                    start
                        .with_timezone(&self.clock.zone())
                        .format("%Y-%m-%d %H:%M")
                        .to_string(),
                    end.with_timezone(&self.clock.zone())
                        .format("%Y-%m-%d %H:%M")
                        .to_string(),
                    false,
                ),
                EventTimeInput::AllDay {
                    start_date,
                    end_date_exclusive,
                } => {
                    let inclusive_end = end_date_exclusive.checked_sub_signed(Duration::days(1))?;
                    (start_date.to_string(), inclusive_end.to_string(), true)
                }
                EventTimeInput::LegacyAllDayUnknown { .. } => {
                    self.set_error("Quick Add cannot edit a legacy all-day draft");
                    return None;
                }
            };
            self.replace_modal(Modal::Form(Box::new(EventForm {
                editor_mode: EditorMode::Create,
                id: None,
                occurrence_id: None,
                occurrence_start: None,
                occurrence_calendar_id: None,
                title: draft.title,
                calendar_index,
                start,
                end,
                all_day,
                location: draft.location,
                notes: draft.notes,
                url: String::new(),
                alarm_state: AlarmEditorState::from_existing(&draft.alarms),
                recurrence: RecurrenceEditorState::from_rules(&draft.recurrence),
                weekday_cursor: WeekdayCursor::Monday,
                weekday_selection: BTreeSet::new(),
                time_zone: self.clock.zone().iana_name(),
                time_zone_provenance: TimeZoneProvenance::ExplicitEvent,
                availability: Availability::Busy,
                span: EventSpan::ThisEvent,
                recurrence_scope: None,
                selected: 0,
                all_day_editor: None,
                all_day_timed_backup: None,
                dirty: true,
                all_day_switched: false,
                all_day_alarm_backup: None,
                blank_title: BlankTitle::Required,
                fallback_time_zone: None,
            })));
            return None;
        }
        match key.code {
            KeyCode::Esc => {
                self.leave_modal();
                self.mutation_state = MutationState::Idle;
            }
            KeyCode::Backspace => {
                if let Some(Modal::QuickAdd(input)) = self.modal_mut() {
                    input.pop();
                }
            }
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                if let Some(Modal::QuickAdd(input)) = self.modal_mut() {
                    input.push(character);
                }
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{backend::CalendarBackend, config::Config, model::Snapshot};
    use chrono::NaiveDate;

    async fn app_with_mock_calendars() -> App {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        App::new(
            Config::default(),
            Snapshot {
                calendars,
                ..Snapshot::default()
            },
        )
    }

    #[tokio::test]
    async fn quick_add_parses_in_the_zone_of_the_clock() {
        use chrono::TimeZone as _;
        // Kiritimati is UTC+14, so 12:30 there is 22:30 UTC on the day before.
        let zone = chrono_tz::Pacific::Kiritimati;
        let instant = zone.with_ymd_and_hms(2026, 9, 1, 9, 0, 0).single().unwrap();
        let mut app = app_with_mock_calendars().await;
        app.clock = crate::app::Clock::Fixed(instant);
        app.active_date = app.clock.today();
        app.begin_quick_add();
        for character in "Lunch 2026-09-10 12:30".chars() {
            app.handle_quick_add(KeyEvent::new(KeyCode::Char(character), KeyModifiers::NONE));
        }
        let preview = app.quick_add_preview();
        let draft = preview.draft.expect("the input is a complete event");
        let EventTimeInput::Timed { start, .. } = draft.time else {
            panic!("a timed draft");
        };
        assert_eq!(
            start,
            chrono::Utc
                .with_ymd_and_hms(2026, 9, 9, 22, 30, 0)
                .single()
                .unwrap()
        );

        app.handle_quick_add(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL));
        let Some(Modal::Form(form)) = app.modal() else {
            panic!("Ctrl-E opens the event form");
        };
        assert_eq!(form.start, "2026-09-10 12:30");
        assert_eq!(form.time_zone, "Pacific/Kiritimati");
    }

    #[tokio::test]
    async fn preview_falls_back_to_empty_input_when_quick_add_is_closed() {
        let app = app_with_mock_calendars().await;
        let preview = app.quick_add_preview();
        assert_eq!(preview.status, QuickAddStatus::Incomplete);
        assert!(preview.draft.is_none());
    }

    #[tokio::test]
    async fn begin_quick_add_opens_an_empty_modal_and_resets_mutation_state() {
        let mut app = app_with_mock_calendars().await;
        app.mutation_state = MutationState::Saving;
        app.begin_quick_add();
        assert_eq!(app.input_line(), Some(""));
        assert!(matches!(app.modal(), Some(Modal::QuickAdd(_))));
        assert_eq!(app.mutation_state, MutationState::Idle);
    }

    #[tokio::test]
    async fn typing_appends_to_the_quick_add_input() {
        let mut app = app_with_mock_calendars().await;
        app.begin_quick_add();
        app.handle_quick_add(KeyEvent::new(KeyCode::Char('M'), KeyModifiers::NONE));
        app.handle_quick_add(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::NONE));
        assert_eq!(app.input_line(), Some("Me"));
    }

    #[tokio::test]
    async fn backspace_removes_the_last_character() {
        let mut app = app_with_mock_calendars().await;
        app.enter_modal(Modal::QuickAdd("Meet".into()));
        app.handle_quick_add(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert_eq!(app.input_line(), Some("Mee"));
    }

    #[tokio::test]
    async fn escape_closes_the_modal_and_returns_to_idle() {
        let mut app = app_with_mock_calendars().await;
        app.begin_quick_add();
        let command = app.handle_quick_add(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE));
        assert!(command.is_none());
        assert!(app.modal().is_none());
        assert_eq!(app.mutation_state, MutationState::Idle);
    }

    #[tokio::test]
    async fn control_s_is_ignored_while_a_save_is_already_in_flight() {
        let mut app = app_with_mock_calendars().await;
        app.enter_modal(Modal::QuickAdd("Lunch 12:30-13:30".into()));
        app.mutation_state = MutationState::Saving;
        let command =
            app.handle_quick_add(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        assert!(command.is_none());
        assert_eq!(app.mutation_state, MutationState::Saving);
    }

    #[tokio::test]
    async fn control_s_without_a_draft_shows_the_first_warning() {
        let mut app = app_with_mock_calendars().await;
        app.begin_quick_add();
        let command =
            app.handle_quick_add(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        assert!(command.is_none());
        assert_eq!(app.status().unwrap().text, "Add an event title");
    }

    #[tokio::test]
    async fn control_s_on_a_read_only_calendar_shows_an_error() {
        let mut app = app_with_mock_calendars().await;
        app.enter_modal(Modal::QuickAdd("#holidays Meeting 14:00".into()));
        let command =
            app.handle_quick_add(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
        assert!(command.is_none());
        assert_eq!(app.status().unwrap().text, "Calendar is read-only");
    }

    #[tokio::test]
    async fn control_e_opens_the_event_form_for_a_timed_draft() {
        let mut app = app_with_mock_calendars().await;
        app.active_date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        app.enter_modal(Modal::QuickAdd("Lunch 12:30-13:30".into()));
        let command =
            app.handle_quick_add(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL));
        assert!(command.is_none());
        let Some(Modal::Form(form)) = app.modal() else {
            panic!("Ctrl-E must open the event form");
        };
        assert_eq!(form.title, "Lunch");
        assert_eq!(form.start, "2026-09-10 12:30");
        assert_eq!(form.end, "2026-09-10 13:30");
        assert!(!form.all_day);
        assert_eq!(form.calendar_index, 0);
        app.leave_modal();
        assert!(app.modal().is_none());
    }

    #[tokio::test]
    async fn control_e_opens_the_event_form_for_an_all_day_draft() {
        let mut app = app_with_mock_calendars().await;
        app.enter_modal(Modal::QuickAdd("Holiday 2026-09-10 all-day".into()));
        let command =
            app.handle_quick_add(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL));
        assert!(command.is_none());
        let Some(Modal::Form(form)) = app.modal() else {
            panic!("Ctrl-E must open the event form");
        };
        assert_eq!(form.title, "Holiday");
        assert_eq!(form.start, "2026-09-10");
        assert_eq!(form.end, "2026-09-10");
        assert!(form.all_day);
        app.leave_modal();
        assert!(app.modal().is_none());
    }

    #[tokio::test]
    async fn control_e_without_a_draft_shows_an_error() {
        let mut app = app_with_mock_calendars().await;
        app.begin_quick_add();
        let command =
            app.handle_quick_add(KeyEvent::new(KeyCode::Char('e'), KeyModifiers::CONTROL));
        assert!(command.is_none());
        assert_eq!(
            app.status().unwrap().text,
            "Fix Quick Add before editing details"
        );
    }

    #[tokio::test]
    async fn unhandled_keys_leave_the_input_unchanged() {
        let mut app = app_with_mock_calendars().await;
        app.begin_quick_add();
        let command = app.handle_quick_add(KeyEvent::new(KeyCode::F(1), KeyModifiers::NONE));
        assert!(command.is_none());
        assert_eq!(app.input_line(), Some(""));
    }

    #[tokio::test]
    async fn control_letter_other_than_s_or_e_does_not_type() {
        let mut app = app_with_mock_calendars().await;
        app.begin_quick_add();
        let command =
            app.handle_quick_add(KeyEvent::new(KeyCode::Char('a'), KeyModifiers::CONTROL));
        assert!(command.is_none());
        assert_eq!(app.input_line(), Some(""));
    }

    #[tokio::test]
    async fn typing_without_a_quick_add_modal_does_nothing() {
        let mut app = app_with_mock_calendars().await;
        let command = app.handle_quick_add(KeyEvent::new(KeyCode::Char('x'), KeyModifiers::NONE));
        assert!(command.is_none());
        assert!(app.modal().is_none());
    }

    #[tokio::test]
    async fn backspace_without_a_quick_add_modal_does_nothing() {
        let mut app = app_with_mock_calendars().await;
        let command = app.handle_quick_add(KeyEvent::new(KeyCode::Backspace, KeyModifiers::NONE));
        assert!(command.is_none());
        assert!(app.modal().is_none());
    }

    #[tokio::test]
    async fn quick_add_all_day_create_uses_the_typed_date_range() {
        let backend = crate::backend::MockBackend::seeded();
        let calendars = backend.calendars().await.unwrap();
        let mut app = App::new(
            Config::default(),
            Snapshot {
                calendars,
                ..Snapshot::default()
            },
        );
        app.enter_modal(Modal::QuickAdd("Holiday 2026-09-10 all-day".into()));
        let Some(AppCommand::Event(EventMutation::Create { event: draft })) =
            app.handle_quick_add(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL))
        else {
            panic!("Quick Add must dispatch a create request");
        };
        assert_eq!(
            draft.time,
            EventTimeInput::AllDay {
                start_date: NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
                end_date_exclusive: NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
            }
        );
        let created = backend.create_event(draft).await.unwrap();
        assert_eq!(
            created.all_day_date_range(),
            Some((
                NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
                NaiveDate::from_ymd_opt(2026, 9, 11).unwrap(),
            ))
        );
    }
}
