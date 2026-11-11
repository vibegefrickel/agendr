use super::attendee_line;
use crate::{
    app::{App, Modal, Zoom},
    model::{Alarm, Attendee, Availability, Event, InvitationStatus},
    ui::{
        calendar_colors::calendar_color_of,
        test_support::{
            FIXTURE_DAY, fixed_berlin_app, popup_rows, popup_style_of, press, render_buffer,
            type_text,
        },
        theme::palette,
    },
};
use crossterm::event::KeyCode;
use ratatui::{
    style::{Modifier, Style},
    text::{Line, Span},
};

const TITLE: &str = " Event Details ";

/// Builds an Agenda app with only the seeded Gym event of the fixture day, changed by
/// `change`.
async fn app_with_gym(change: impl FnOnce(&mut Event)) -> App {
    fixed_berlin_app(|events| {
        events.retain(|event| event.id == "mock-gym");
        change(&mut events[0]);
    })
    .await
}

/// Draws `app` and gives the rows of the Details popup, as the user sees them.
fn render(app: &mut App, width: u16, height: u16) -> Vec<String> {
    popup_rows(&render_buffer(app, width, height), TITLE)
}

fn attendee(name: &str, email: &str, status: InvitationStatus) -> Attendee {
    Attendee {
        name: name.into(),
        email: email.into(),
        status,
        ..Attendee::default()
    }
}

#[tokio::test]
async fn details_list_every_field_of_a_full_event_in_order() {
    let mut app = app_with_gym(|gym| {
        gym.location = "Gym hall".into();
        gym.organizer = Some(attendee(
            "Olga",
            "olga@example.com",
            InvitationStatus::Accepted,
        ));
        gym.attendees = vec![
            Attendee {
                role: "required".into(),
                participant_type: "person".into(),
                ..attendee("Anna", "anna@example.com", InvitationStatus::Accepted)
            },
            attendee("", "bo@example.com", InvitationStatus::Declined),
        ];
        gym.alarms = vec![
            Alarm {
                relative_seconds: Some(-900),
                absolute_date: None,
                is_editable: true,
            },
            Alarm {
                relative_seconds: Some(-86400),
                absolute_date: None,
                is_editable: true,
            },
        ];
        gym.availability = Availability::Free;
        gym.url = "https://example.com/gym".into();
        gym.notes = "Bring shoes".into();
    })
    .await;
    press(&mut app, KeyCode::Enter);
    let buffer = render_buffer(&mut app, 100, 40);
    assert_eq!(
        popup_rows(&buffer, TITLE)[..20],
        [
            "",
            " Gym",
            "",
            " Calendar      Personal",
            " Date          Wednesday, 14 January 2026",
            " Time          18:00–19:30",
            " Location      Gym hall",
            " Organizer     Olga olga@example.com",
            "",
            " Attendees (read-only via EventKit)",
            " ✓ Anna  accepted · required · person",
            " × bo@example.com  declined",
            " Reminders     15 minute(s) before, 1 day(s) before",
            " Availability  free",
            " URL           https://example.com/gym",
            "",
            " Notes",
            " Bring shoes",
            "",
            "",
        ]
    );
    let text = palette().text;
    let muted = palette().muted;
    assert_eq!(
        popup_style_of(&buffer, TITLE, "Gym "),
        (text, Modifier::BOLD)
    );
    assert_eq!(
        popup_style_of(&buffer, TITLE, "Calendar "),
        (muted, Modifier::empty())
    );
    assert_eq!(
        popup_style_of(&buffer, TITLE, "Personal"),
        (
            calendar_color_of(&app.snapshot.calendars, "personal"),
            Modifier::empty()
        )
    );
    assert_eq!(
        popup_style_of(&buffer, TITLE, "Gym hall"),
        (text, Modifier::empty())
    );
    assert_eq!(
        popup_style_of(&buffer, TITLE, "Attendees"),
        (muted, Modifier::empty())
    );
    assert_eq!(
        popup_style_of(&buffer, TITLE, "Notes"),
        (muted, Modifier::empty())
    );
    assert_eq!(
        popup_style_of(&buffer, TITLE, "Bring"),
        (text, Modifier::empty())
    );
    assert_eq!(
        popup_style_of(&buffer, TITLE, "https"),
        (palette().accent, Modifier::empty())
    );
}

#[tokio::test]
async fn details_of_a_plain_all_day_event_show_only_the_fixed_rows() {
    let mut app = app_with_gym(|gym| {
        gym.all_day = true;
        gym.all_day_start_date = Some(FIXTURE_DAY);
        gym.all_day_end_date_exclusive = Some(FIXTURE_DAY.succ_opt().unwrap());
    })
    .await;
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        render(&mut app, 100, 40)[..9],
        [
            "",
            " Gym",
            "",
            " Calendar      Personal",
            " Date          Wednesday, 14 January 2026",
            " Time          All day",
            " Availability  busy",
            "",
            "",
        ]
    );
}

#[tokio::test]
async fn details_show_each_line_of_multi_line_notes_in_its_own_row() {
    let mut app = app_with_gym(|gym| gym.notes = "Bring shoes\nand a towel".into()).await;
    press(&mut app, KeyCode::Enter);
    assert_eq!(
        render(&mut app, 100, 40)[7..12],
        ["", " Notes", " Bring shoes", " and a towel", ""]
    );
}

#[tokio::test]
async fn details_show_each_line_of_an_address_in_the_value_column() {
    let mut app = app_with_gym(|gym| {
        gym.location = "HNO-Praxis\nAugustusplatz 1\r\n\nLeipzig".into();
    })
    .await;
    press(&mut app, KeyCode::Enter);
    let rows = render(&mut app, 100, 40);
    let first = rows
        .iter()
        .position(|row| row.starts_with(" Location"))
        .unwrap();
    assert_eq!(
        rows[first..first + 3],
        [
            " Location      HNO-Praxis",
            "               Augustusplatz 1",
            "               Leipzig",
        ]
    );
}

#[tokio::test]
async fn j_scrolls_long_details_text_up_by_one_row() {
    let mut app = app_with_gym(|gym| {
        gym.notes = "Note line ".repeat(40);
    })
    .await;
    press(&mut app, KeyCode::Enter);
    let rows = render(&mut app, 60, 20);
    press(&mut app, KeyCode::Char('j'));
    let Some(Modal::Details { scroll }) = app.modal() else {
        panic!("Details stays open");
    };
    assert_eq!(*scroll, 1);
    let scrolled = render(&mut app, 60, 20);
    // The padding rows of the popup stay. The text between them moves up by one row.
    let last = rows.len() - 1;
    assert_eq!(rows[1..4], [" Gym", "", " Calendar      Personal"]);
    assert_eq!(scrolled[1..3], ["", " Calendar      Personal"]);
    assert_eq!(scrolled[1..last - 1], rows[2..last]);
    assert_eq!((rows[last].as_str(), scrolled[last].as_str()), ("", ""));
}

#[tokio::test]
async fn details_over_the_seven_day_grid_show_a_wide_title_and_clear_the_rest() {
    // The 7-day grid fills the popup area, so a missing clear shows in the blank cells.
    let mut app = app_with_gym(|gym| gym.title = "会議 Gym".into()).await;
    type_text(&mut app, "+++");
    assert_eq!(app.zoom, Zoom::Days(7));
    press(&mut app, KeyCode::Enter);
    let rows = render(&mut app, 100, 40);
    assert_eq!(
        rows[..7],
        [
            "",
            " 会議 Gym",
            "",
            " Calendar      Personal",
            " Date          Wednesday, 14 January 2026",
            " Time          18:00–19:30",
            " Availability  busy",
        ]
    );
    assert_eq!(rows[7..], vec![""; rows.len() - 7]);
}

#[test]
fn attendee_lines_mark_each_status_and_skip_unknown_roles() {
    let marker = Style::default().fg(palette().accent);
    let name = Style::default().fg(palette().text);
    let metadata = Style::default().fg(palette().muted);
    let line = |symbol: &str, who: &str, details: &str| {
        Line::from(vec![
            Span::styled(format!("{symbol} "), marker),
            Span::styled(who.to_owned(), name),
            Span::styled(format!("  {details}"), metadata),
        ])
    };
    let cases = [
        (
            Attendee {
                role: "unknown".into(),
                participant_type: "unknown".into(),
                ..attendee("", "a@example.com", InvitationStatus::Accepted)
            },
            line("✓", "a@example.com", "accepted"),
        ),
        (
            Attendee {
                role: "chair".into(),
                ..attendee("Bo", "", InvitationStatus::Declined)
            },
            line("×", "Bo", "declined · chair"),
        ),
        (
            Attendee {
                participant_type: "room".into(),
                ..attendee("Cem", "", InvitationStatus::Tentative)
            },
            line("?", "Cem", "maybe · room"),
        ),
        (
            Attendee {
                is_current_user: true,
                ..attendee("Dana", "", InvitationStatus::Pending)
            },
            line("…", "Dana", "pending · you"),
        ),
        (
            attendee("Eli", "", InvitationStatus::Delegated),
            line("•", "Eli", "delegated"),
        ),
        (
            attendee("Fay", "", InvitationStatus::Unknown),
            line("•", "Fay", "unknown"),
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(attendee_line(&input), expected, "{input:?}");
    }
}

#[tokio::test]
async fn details_of_an_event_that_a_refresh_removed_draw_no_popup() {
    let mut app = app_with_gym(|_| {}).await;
    press(&mut app, KeyCode::Enter);
    assert!(matches!(app.mode(), crate::app::Mode::Details));
    app.snapshot.events.clear();
    assert!(app.details_event_ref().is_none());
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(100, 40)).unwrap();
    terminal.draw(|frame| crate::ui::draw(frame, &app)).unwrap();
    assert!(!crate::ui::test_support::rendered(&terminal).contains(TITLE));
}
