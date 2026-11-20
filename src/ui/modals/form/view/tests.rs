use crate::{
    app::{App, EventForm, FormAccess, Modal, Zoom},
    model::{Attendee, InvitationStatus},
    ui::test_support::{dense_day_app, render_buffer},
};
use tuilibr::frame::buffer;

/// Gives `count` attendees with the names `Person 00`, `Person 01` and so on.
fn attendees(count: usize) -> Vec<Attendee> {
    (0..count)
        .map(|index| Attendee {
            name: format!("Person {index:02}"),
            status: InvitationStatus::Accepted,
            ..Attendee::default()
        })
        .collect()
}

/// Opens the form of the first event with `notes` and `count` attendees.
async fn form_app(notes: &str, count: usize, read_only: bool) -> App {
    let mut app = dense_day_app(1, false).await;
    app.zoom = Zoom::Days(1);
    let mut event = app.snapshot.events[0].clone();
    event.notes = notes.into();
    event.attendees = attendees(count);
    event.alarms.clear();
    let mut form = EventForm::from_event(&event, &app.snapshot.calendars, &app.clock);
    if read_only {
        form.access = FormAccess::ReadOnly { scroll: 0 };
    }
    app.enter_modal(Modal::Form(Box::new(form)));
    app
}

/// Gives the rendered rows of `app` as one text.
fn screen(app: &mut App, width: u16, height: u16) -> String {
    buffer::rows(&render_buffer(app, width, height)).join("\n")
}

#[tokio::test]
async fn the_read_only_form_shows_every_line_of_the_notes_and_wraps_a_long_line() {
    let long = "word ".repeat(30);
    let mut app = form_app(&format!("Dial-in\n\n{long}end"), 0, true).await;
    let rows = buffer::rows(&render_buffer(&mut app, 120, 40));
    let notes = rows.iter().position(|row| row.contains("Notes:")).unwrap();
    assert!(rows[notes].contains("Notes:          Dial-in"), "{rows:#?}");
    // The blank note line keeps its row, and the long line wraps into the value column.
    assert!(!rows[notes + 1].contains("word"), "{rows:#?}");
    let column = rows[notes].find("Dial-in").unwrap();
    assert_eq!(rows[notes + 2].find("word"), Some(column), "{rows:#?}");
    assert_eq!(rows[notes + 3].find("word"), Some(column), "{rows:#?}");
    assert!(rows[notes + 3].contains("end"), "{rows:#?}");
    assert!(rows[notes + 4].contains("URL:"), "{rows:#?}");
}

#[tokio::test]
async fn the_read_only_alerts_row_shows_no_key_hint() {
    let mut app = form_app("", 0, true).await;
    let contents = screen(&mut app, 120, 40);
    assert!(contents.contains("Alerts:         None"), "{contents}");
    assert!(!contents.contains("a add alarm"), "{contents}");
    let mut app = form_app("", 0, false).await;
    assert!(screen(&mut app, 120, 40).contains("a add alarm"));
}

#[tokio::test]
async fn the_read_only_form_scrolls_to_every_attendee_and_stops_at_its_limit() {
    let mut app = form_app("one\ntwo\nthree", 60, true).await;
    let mut seen = std::collections::BTreeSet::new();
    let mut previous = None;
    for _ in 0..200 {
        let contents = screen(&mut app, 80, 24);
        seen.extend((0..60).filter(|index| contents.contains(&format!("Person {index:02}"))));
        let FormAccess::ReadOnly { scroll } = app.event_form().unwrap().access else {
            panic!("the form stays read-only");
        };
        if previous == Some(scroll) {
            break;
        }
        previous = Some(scroll);
        app.handle_key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Down,
            crossterm::event::KeyModifiers::NONE,
        ));
    }
    assert_eq!(seen.len(), 60, "{seen:?}");
    // At the limit, the last row of the text is the last row of the popup.
    assert!(screen(&mut app, 80, 24).contains("Repeat summary:"));
}

#[tokio::test]
async fn the_editable_form_counts_the_attendees_that_do_not_fit() {
    let mut app = form_app("", 60, false).await;
    let fields = app.event_form().unwrap().visible_fields().len();
    let mut seen = std::collections::BTreeSet::new();
    let mut summary = false;
    let count_row = |seen: usize| format!("… {} more attendees", 60 - seen);
    // The field move skips the people rows. Each field selection shows a window of the rows,
    // and together the windows show every attendee row and the count of the rest.
    for selected in 0..fields {
        app.event_form_mut().unwrap().selected = selected;
        let contents = screen(&mut app, 80, 24);
        seen.extend((0..60).filter(|index| contents.contains(&format!("Person {index:02}"))));
        summary |= contents.contains("more attendees");
    }
    let mut app_at_url = app;
    let url = app_at_url
        .event_form()
        .unwrap()
        .visible_fields()
        .iter()
        .position(|field| *field == crate::app::FormField::Url)
        .unwrap();
    app_at_url.event_form_mut().unwrap().selected = url + 1;
    let contents = screen(&mut app_at_url, 80, 24);
    assert!(contents.contains(&count_row(seen.len())), "{contents}");
    assert!(!seen.is_empty());
    assert_eq!(
        seen.iter().copied().collect::<Vec<_>>(),
        (0..seen.len()).collect::<Vec<_>>()
    );
    assert!(summary, "{seen:?}");
    assert!(seen.len() < 60, "a long list ends with the count row");
}
