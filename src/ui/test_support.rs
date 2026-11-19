use crate::app::{Clock, ClockZone};
use crate::ui::draw;
use crate::{
    app::{App, Zoom},
    model::Event,
};
use crate::{
    backend::CalendarBackend,
    config::Config,
    model::{AuthorizationStatus, Snapshot},
};
use chrono::{DateTime, Duration, TimeZone};
use chrono::{NaiveDate, NaiveDateTime, Utc};
use ratatui::{
    Terminal,
    backend::TestBackend,
    buffer::Buffer,
    style::{Color, Modifier},
};

/// Converts a local wall-clock text to a UTC instant in the zone of the renderer. The schedule
/// of a fixture stays the same on every machine. No test changes the process time zone.
pub(crate) fn fixture_local_utc(local: &str) -> DateTime<Utc> {
    NaiveDateTime::parse_from_str(local, "%Y-%m-%d %H:%M")
        .unwrap()
        .and_local_timezone(ClockZone::Machine)
        .single()
        .unwrap()
        .with_timezone(&Utc)
}

/// Gives the UTC instant of a local wall time on `day`.
pub(crate) fn fixture_local_time(day: NaiveDate, time: &str) -> DateTime<Utc> {
    fixture_local_utc(&format!("{} {time}", day.format("%Y-%m-%d")))
}

/// Builds an app with `count` copies of one seeded event on one day, timed or all-day.
pub(crate) async fn dense_day_app(count: usize, all_day: bool) -> App {
    let backend = crate::backend::MockBackend::seeded();
    let mut calendars = backend.calendars().await.unwrap();
    for calendar in &mut calendars {
        calendar.enabled = true;
    }
    let template = backend
        .events(
            Utc::now() - Duration::days(7),
            Utc::now() + Duration::days(7),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| !event.all_day)
        .unwrap();
    let date = template
        .start
        .with_timezone(&ClockZone::Machine)
        .date_naive();
    let events = (0..count)
        .map(|index| {
            let mut event: Event = template.clone();
            event.id = format!("dense-{index}");
            event.title = format!("Dense event {index}");
            if all_day {
                event.all_day = true;
                event.all_day_start_date = Some(date);
                event.all_day_end_date_exclusive = Some(date + Duration::days(1));
            }
            event
        })
        .collect();
    let snapshot = Snapshot {
        calendars,
        events,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: None,
    };
    let mut app = App::with_clock(Config::default(), snapshot, dense_day_clock(date));
    app.active_date = date;
    app
}

/// Gives the fixed clock of `dense_day_app`: noon of `date` in the zone of the machine. The
/// seeded events of the day end before 9:30 or start at 13:00, so the now line never crosses
/// a box edge at any time of the test run.
fn dense_day_clock(date: NaiveDate) -> Clock {
    let zone: chrono_tz::Tz = iana_time_zone::get_timezone().unwrap().parse().unwrap();
    let noon = zone
        .from_local_datetime(&date.and_hms_opt(12, 0, 0).unwrap())
        .single()
        .unwrap();
    Clock::Fixed(noon)
}

/// Pins a fixture to the 30-minute rows that the geometry tests encode. The window is longer
/// than the grid of a 60-row terminal, so the zoom keeps 30-minute rows. Such a grid shows the
/// whole day from midnight.
pub(crate) fn pin_half_hour_rows(app: &mut App) {
    app.config.timeline.day_start = "00:00".into();
    app.config.timeline.day_end = "23:30".into();
    app.timeline_start_minute = 0;
}

/// Builds the dense app of seven timed events with 27 August 2026 as the active date.
pub(crate) async fn august_27_mixed_event_app() -> App {
    let mut app = dense_day_app(7, false).await;
    let day = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
    let schedule = [
        (
            "Maria Fieldstone-Vacation",
            "2026-08-16 00:00",
            "2026-08-31 23:59",
        ),
        (
            "Lena Anne Berglund-Homeoffice",
            "2026-08-27 08:00",
            "2026-08-27 17:00",
        ),
        (
            "NAS Backup Disk Check Run 1",
            "2026-08-27 09:00",
            "2026-08-27 09:30",
        ),
        ("Dev Stand-up", "2026-08-27 09:45", "2026-08-27 10:00"),
        ("Children - Music", "2026-08-27 12:30", "2026-08-27 13:30"),
        (
            "Service Review: Tickets in Jira (Northwind and Globex)",
            "2026-08-27 15:45",
            "2026-08-27 16:00",
        ),
        (
            "Service Review: Northwind (Servicedesk tickets)",
            "2026-08-27 16:00",
            "2026-08-27 16:15",
        ),
    ];
    for (event, (title, start, end)) in app.snapshot.events.iter_mut().zip(schedule) {
        event.title = title.into();
        event.start = fixture_local_utc(start);
        event.end = fixture_local_utc(end);
    }
    let mut all_day = app.snapshot.events[0].clone();
    all_day.id = "sommerferien".into();
    all_day.title = "Sommerferien".into();
    all_day.all_day = true;
    all_day.all_day_start_date = Some(day);
    all_day.all_day_end_date_exclusive = Some(day + Duration::days(1));
    app.snapshot.events.push(all_day);
    app.active_date = day;
    app
}

/// Gives the symbols of each row of the buffer, from top to bottom.
pub(crate) fn buffer_rows(buffer: &Buffer) -> Vec<String> {
    (0..buffer.area.height)
        .map(|y| {
            (0..buffer.area.width)
                .map(|x| buffer[(x, y)].symbol())
                .collect()
        })
        .collect()
}

/// Gives the top left cell of the first match of `needle` in the buffer. The column counts
/// cells, so that a wide glyph before the match does not move it.
pub(crate) fn find_in_buffer(buffer: &Buffer, needle: &str) -> Option<(u16, u16)> {
    let length = needle.chars().count();
    (0..buffer.area.height).find_map(|y| {
        let symbols = (0..buffer.area.width)
            .map(|x| buffer[(x, y)].symbol())
            .collect::<Vec<_>>();
        (0..symbols.len().saturating_sub(length.saturating_sub(1)))
            .find(|&x| symbols[x..x + length].concat() == needle)
            .and_then(|x| u16::try_from(x).ok())
            .map(|x| (x, y))
    })
}

/// Joins the symbols of every cell of the test terminal into one text.
pub(crate) fn rendered(terminal: &Terminal<TestBackend>) -> String {
    terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect()
}

/// Draws one agenda frame under the `AGENDR_LOG` directives and returns the log text.
pub(crate) async fn agenda_frame_log(directives: &str) -> String {
    use tracing_subscriber::layer::SubscriberExt as _;
    let mut app = august_27_mixed_event_app().await;
    app.zoom = Zoom::Agenda;
    let buffer = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u8>::new()));
    let writer = std::sync::Arc::clone(&buffer);
    let subscriber = tracing_subscriber::registry()
        .with(tracing_subscriber::EnvFilter::new(directives))
        .with(
            tracing_subscriber::fmt::layer()
                .with_ansi(false)
                .with_writer(move || SharedBuffer(std::sync::Arc::clone(&writer))),
        );
    let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
    tracing::subscriber::with_default(subscriber, || {
        terminal.draw(|frame| draw(frame, &app)).unwrap();
    });
    String::from_utf8(buffer.lock().unwrap().clone()).unwrap()
}

/// A log writer that keeps the text for the assertions.
pub(super) struct SharedBuffer(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

impl std::io::Write for SharedBuffer {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// The fixed date of the popup tests: a Wednesday in a month without DST changes.
pub(crate) const FIXTURE_DAY: NaiveDate =
    NaiveDate::from_ymd_opt(2026, 1, 14).expect("valid fixture date");

/// Builds an Agenda app at 10:30 in Europe/Berlin on `FIXTURE_DAY` with the seeded calendars.
/// `change` edits the seeded events first, so that each test keeps only the events it reads.
pub(crate) async fn fixed_berlin_app(change: impl FnOnce(&mut Vec<Event>)) -> App {
    use chrono::TimeZone as _;
    let backend =
        crate::backend::MockBackend::seeded_at_in(&chrono_tz::Europe::Berlin, FIXTURE_DAY);
    let now = chrono_tz::Europe::Berlin
        .from_local_datetime(&FIXTURE_DAY.and_hms_opt(10, 30, 0).unwrap())
        .single()
        .unwrap();
    let calendars = backend.calendars().await.unwrap();
    let mut events = backend
        .events(
            now.to_utc() - Duration::days(7),
            now.to_utc() + Duration::days(7),
            &[],
        )
        .await
        .unwrap();
    change(&mut events);
    let snapshot = Snapshot {
        calendars,
        events,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(now.to_utc()),
    };
    let mut app = App::with_clock(Config::default(), snapshot, Clock::Fixed(now));
    app.zoom = Zoom::Agenda;
    app.apply_update(crate::app::WorkerUpdate::RangeLoaded(
        app.visible_range_request_id,
    ));
    app
}

/// Sends one key without modifiers, as the terminal does for a plain key press.
pub(crate) fn press(app: &mut App, code: crossterm::event::KeyCode) {
    app.handle_key(crossterm::event::KeyEvent::new(
        code,
        crossterm::event::KeyModifiers::NONE,
    ));
}

/// Types `text` key by key.
pub(crate) fn type_text(app: &mut App, text: &str) {
    for character in text.chars() {
        press(app, crossterm::event::KeyCode::Char(character));
    }
}

/// Draws `app` into a `width` x `height` test terminal, as the event loop does.
pub(crate) fn render_buffer(app: &mut App, width: u16, height: u16) -> Buffer {
    let (_, view) =
        crate::ui::sync_timeline_viewport(app, ratatui::layout::Rect::new(0, 0, width, height));
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal
        .draw(|frame| crate::ui::draw_view(frame, app, &view))
        .unwrap();
    terminal.backend().buffer().clone()
}

/// The inner rect of a popup: the columns and rows between its four borders.
struct PopupInner {
    left: u16,
    right: u16,
    top: u16,
    bottom: u16,
}

/// Gives the visible cells of row `y` between the columns `left` and `right`. A wide symbol
/// fills more than one cell, so the reader skips the cells that it covers.
fn visible_cells(buffer: &Buffer, y: u16, left: u16, right: u16) -> Vec<(u16, &str)> {
    let mut cells = Vec::new();
    let mut x = left;
    while x < right {
        let symbol = buffer[(x, y)].symbol();
        cells.push((x, symbol));
        let width = u16::try_from(crate::ui::text::display_width(symbol)).unwrap();
        x += width.max(1);
    }
    cells
}

/// Tells whether the visible cells from `index` on show `text`.
fn shows_at(cells: &[(u16, &str)], index: usize, text: &str) -> bool {
    let mut rest = text;
    for (_, symbol) in cells.iter().skip(index) {
        if rest.is_empty() {
            break;
        }
        let Some(after) = rest.strip_prefix(symbol) else {
            return false;
        };
        rest = after;
    }
    rest.is_empty()
}

/// Finds the dialog box border with `title` and gives its inner rect: the rows and the columns
/// inside the border, with the padding.
fn popup_inner(buffer: &Buffer, title: &str) -> PopupInner {
    let area = buffer.area;
    let border_title = format!("─ {title} ");
    let (top, left) = (0..area.height)
        .find_map(|y| {
            let cells = visible_cells(buffer, y, 0, area.width);
            let index = (0..cells.len()).find(|&index| {
                cells[index].1 == "╭" && shows_at(&cells, index + 1, &border_title)
            })?;
            Some((y, cells[index].0))
        })
        .unwrap();
    let right = ((left + 1)..area.width)
        .find(|&x| buffer[(x, top)].symbol() == "╮")
        .unwrap();
    let bottom = ((top + 1)..area.height)
        .find(|&y| buffer[(left, y)].symbol() == "╰")
        .unwrap();
    PopupInner {
        left: left + 1,
        right,
        top: top + 1,
        bottom,
    }
}

/// Gives the rows inside the popup border with `title`, without the trailing blanks.
pub(crate) fn popup_rows(buffer: &Buffer, title: &str) -> Vec<String> {
    let inner = popup_inner(buffer, title);
    (inner.top..inner.bottom)
        .map(|y| {
            visible_cells(buffer, y, inner.left, inner.right)
                .into_iter()
                .map(|(_, symbol)| symbol)
                .collect::<String>()
                .trim_end()
                .to_owned()
        })
        .collect()
}

/// Gives the foreground and the modifiers of the first cell of `needle` inside the popup with
/// `title`. The search never leaves the popup, so text next to it cannot match.
pub(crate) fn popup_style_of(buffer: &Buffer, title: &str, needle: &str) -> (Color, Modifier) {
    let inner = popup_inner(buffer, title);
    let (x, y) = (inner.top..inner.bottom)
        .find_map(|y| {
            let cells = visible_cells(buffer, y, inner.left, inner.right);
            let index = (0..cells.len()).find(|&index| shows_at(&cells, index, needle))?;
            Some((cells[index].0, y))
        })
        .unwrap_or_else(|| panic!("{needle:?} is not inside the popup {title:?}"));
    (buffer[(x, y)].fg, buffer[(x, y)].modifier)
}
