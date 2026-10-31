use crate::app::ClockZone;
use crate::ui::draw;
use crate::{
    app::{App, View},
    model::Event,
};
use crate::{
    backend::CalendarBackend,
    config::Config,
    model::{AuthorizationStatus, Snapshot},
};
use chrono::{DateTime, Duration};
use chrono::{NaiveDate, NaiveDateTime, Utc};
use ratatui::{Terminal, backend::TestBackend};

/// Timeline geometry intentionally follows the user's local calendar. A
/// fixture therefore starts from local wall-clock text and derives its UTC
/// provider instant through the same local zone the renderer uses. This
/// keeps its 08:00–17:00 schedule identical on UTC CI and Europe/Berlin,
/// without mutating process-wide TZ in parallel tests or hard-coding DST.
pub(crate) fn fixture_local_utc(local: &str) -> DateTime<Utc> {
    NaiveDateTime::parse_from_str(local, "%Y-%m-%d %H:%M")
        .unwrap()
        .and_local_timezone(ClockZone::Machine)
        .single()
        .unwrap()
        .with_timezone(&Utc)
}

pub(crate) fn fixture_local_time(day: NaiveDate, time: &str) -> DateTime<Utc> {
    fixture_local_utc(&format!("{} {time}", day.format("%Y-%m-%d")))
}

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
    let mut app = App::new(
        Config::default(),
        Snapshot {
            calendars,
            events,
            authorization: AuthorizationStatus::FullAccess,
            updated_at: None,
        },
    );
    app.active_date = date;
    app
}

/// Pins a fixture to the 30-minute rows that the geometry tests encode. The window is longer
/// than the grid of a 60-row terminal, so the zoom keeps 30-minute rows. Such a grid shows the
/// whole day from midnight.
pub(crate) fn pin_half_hour_rows(app: &mut App) {
    app.config.timeline.day_start = "00:00".into();
    app.config.timeline.day_end = "23:30".into();
    app.timeline_start_minute = 0;
}

pub(crate) async fn august_27_mixed_event_app() -> App {
    let mut app = dense_day_app(7, false).await;
    let day = NaiveDate::from_ymd_opt(2026, 8, 27).unwrap();
    let schedule = [
        (
            "Maxim Granitskiy-Vacation",
            "2026-08-16 00:00",
            "2026-08-31 23:59",
        ),
        (
            "Sven Olde Daalhuis-Homeoffice",
            "2026-08-27 08:00",
            "2026-08-27 17:00",
        ),
        (
            "QNAP Festplatte Dima Disk 1",
            "2026-08-27 09:00",
            "2026-08-27 09:30",
        ),
        ("Dev Stand-up", "2026-08-27 09:45", "2026-08-27 10:00"),
        ("Veronica - Music", "2026-08-27 12:30", "2026-08-27 13:30"),
        (
            "Service Review: Tickets in Jira (Cloudvoid and Bestex)",
            "2026-08-27 15:45",
            "2026-08-27 16:00",
        ),
        (
            "Service Review: Cloudvoid (ConnectWise tickets)",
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

pub(crate) fn rendered(terminal: &Terminal<TestBackend>) -> String {
    terminal
        .backend()
        .buffer()
        .content
        .iter()
        .map(ratatui::buffer::Cell::symbol)
        .collect()
}

/// Draws one agenda frame under the `CARL_LOG` directives and returns the log text.
pub(crate) async fn agenda_frame_log(directives: &str) -> String {
    use tracing_subscriber::layer::SubscriberExt as _;
    let mut app = august_27_mixed_event_app().await;
    app.view = View::Agenda;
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
