//! The opt-in live tests of the helper against a temporary calendar in the real `EventKit` store.
//!
//! Each test is `#[ignore]` and also skips without `AGENDR_LIVE_CALENDAR_TEST=1`, so that
//! `cargo test -- --ignored` for the performance audit never touches the calendars. Run them
//! with `just live-test`. Each test creates its own calendar `agendr-live-test-<unique>`, names
//! only that calendar and its events in its requests, and deletes the calendar at the end.

#![expect(
    clippy::tests_outside_test_module,
    reason = "an integration test crate holds its tests at the crate root by design"
)]
use agendr::{
    backend::{CalendarBackend, EventKitBackend},
    model::{
        AlarmMutation, AuthorizationStatus, CreateCalendarRequest, DeleteCalendarRequest, Event,
        EventDraft, EventSpan, EventTimeInput, EventTimeMutation, FetchRequest, InstantRange,
        TimeZoneProvenance, local_time,
    },
};
use jiff::{
    Timestamp,
    civil::{Date, date},
    tz::TimeZone,
};
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::sync::broadcast;

const OPT_IN: &str = "AGENDR_LIVE_CALENDAR_TEST";
/// The day of the test events. It is far from a DST change in Europe/Berlin.
const DAY: Date = date(2027, 3, 10);

/// If the user opts in and a helper build exists, gives the path of the debug helper.
fn live_service() -> Option<PathBuf> {
    if std::env::var(OPT_IN).as_deref() != Ok("1") {
        eprintln!("skipping live calendar test; set {OPT_IN}=1 or run `just live-test`");
        return None;
    }
    let service = std::env::var_os("AGENDR_SERVICE").map_or_else(
        || PathBuf::from("macos-calendar-service/.build/debug/agendr-service"),
        PathBuf::from,
    );
    if service.is_file() {
        Some(service)
    } else {
        eprintln!("skipping live calendar test; build macos-calendar-service first");
        None
    }
}

async fn connect(service: &Path) -> EventKitBackend {
    EventKitBackend::connect(Some(service)).await.unwrap()
}

/// Asks for access only when the user did not answer yet, so that the first run can prompt.
async fn has_full_access(backend: &EventKitBackend) -> bool {
    let mut status = backend.authorization_status().await.unwrap();
    if status == AuthorizationStatus::NotDetermined {
        status = backend.request_access().await.unwrap();
    }
    if status != AuthorizationStatus::FullAccess {
        eprintln!("skipping live calendar test; calendar access is {status:?}, not full access");
    }
    status == AuthorizationStatus::FullAccess
}

/// The calendar of one test. Its drop deletes it, also after a failed assertion.
struct TemporaryCalendar {
    service: PathBuf,
    id: String,
    title: String,
}

impl TemporaryCalendar {
    /// Creates the calendar in a writable source and prefers a local "On My Mac" source.
    async fn create(backend: &EventKitBackend, service: &Path) -> Option<Self> {
        let capabilities = backend.calendar_capabilities().await.unwrap();
        if !(capabilities.can_create && capabilities.can_delete) {
            eprintln!("skipping live calendar test; the helper cannot create and delete calendars");
            return None;
        }
        let sources = backend.calendar_sources().await.unwrap();
        let Some(source) = sources
            .iter()
            .filter(|source| source.is_writable)
            .min_by_key(|source| source.source_type != "local")
        else {
            eprintln!("skipping live calendar test; no writable calendar source exists");
            return None;
        };
        let title = format!(
            "agendr-live-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_nanos())
        );
        let request = CreateCalendarRequest {
            title: title.clone(),
            color: "#808080".into(),
            source_id: source.id.clone(),
        };
        let calendar = backend
            .create_calendar(request)
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "calendar.create of {title} failed: {error}; if it exists, remove it by hand"
                )
            });
        eprintln!(
            "created the test calendar {title} in the source {}",
            source.title
        );
        Some(Self {
            service: service.to_path_buf(),
            id: calendar.id,
            title,
        })
    }

    fn ids(&self) -> [String; 1] {
        [self.id.clone()]
    }
}

impl Drop for TemporaryCalendar {
    fn drop(&mut self) {
        let service = self.service.clone();
        let request = DeleteCalendarRequest {
            calendar_id: self.id.clone(),
        };
        // A drop cannot await, and the test runtime cannot block inside itself. A thread with its
        // own runtime and a new helper deletes the calendar, also when the old helper failed.
        let result = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| error.to_string())?;
            runtime
                .block_on(async {
                    EventKitBackend::connect(Some(&service))
                        .await?
                        .delete_calendar(request)
                        .await
                })
                .map_err(|error| error.to_string())
        })
        .join()
        .unwrap_or_else(|_| Err("the delete thread panicked".into()));
        match result {
            Ok(_) => eprintln!("deleted the test calendar {}", self.title),
            Err(error) => {
                let message = format!(
                    "could not delete the test calendar {}: {error}; remove it by hand in Calendar",
                    self.title
                );
                // A second panic during an unwind aborts, so a failed test only prints.
                assert!(std::thread::panicking(), "{message}");
                eprintln!("{message}");
            }
        }
    }
}

fn utc(text: &str) -> Timestamp {
    text.parse().unwrap()
}

/// The fetch range around `DAY`.
fn range() -> (Timestamp, Timestamp) {
    (utc("2027-03-01T00:00:00Z"), utc("2027-04-01T00:00:00Z"))
}

fn draft(calendar_id: &str, title: &str, time: EventTimeInput) -> EventDraft {
    let berlin = TimeZone::get("Europe/Berlin").unwrap();
    let mut draft = EventDraft::new_in(
        &berlin,
        utc("2027-03-01T08:00:00Z"),
        calendar_id.into(),
        DAY,
    );
    draft.title = title.into();
    draft.time = time;
    draft
}

async fn fetch(backend: &EventKitBackend, calendar: &TemporaryCalendar) -> Vec<Event> {
    let (start, end) = range();
    let request = FetchRequest {
        instant_range: InstantRange { start, end },
        all_day_range: None,
    };
    backend
        .fetch_events(request, &calendar.ids())
        .await
        .unwrap()
}

// Without the store reset after `storeChanged`, helper A serves its stale store and misses the
// event that helper B created.
#[tokio::test]
#[ignore = "touches the real calendars; run `just live-test`"]
async fn helper_sees_an_event_from_another_process_after_store_changed() {
    let Some(service) = live_service() else {
        return;
    };
    let first = connect(&service).await;
    if !has_full_access(&first).await {
        return;
    }
    let Some(calendar) = TemporaryCalendar::create(&first, &service).await else {
        return;
    };
    let second = connect(&service).await;
    assert!(fetch(&first, &calendar).await.is_empty());
    let mut changes = first.subscribe_changes();
    let time = EventTimeInput::timed(utc("2027-03-12T09:00:00Z"), utc("2027-03-12T10:00:00Z"));
    let created = second
        .create_event(draft(
            &calendar.id,
            "agendr live store reset",
            time.unwrap(),
        ))
        .await
        .unwrap();
    // A late notification of the calendar save of A can come first. Each notification gets a
    // fetch until the event of B shows. Without the reset, the loop times out.
    let sees_the_event = async {
        loop {
            assert_ne!(
                changes.recv().await,
                Err(broadcast::error::RecvError::Closed),
                "helper A closed its change channel"
            );
            let events = fetch(&first, &calendar).await;
            if events
                .iter()
                .any(|event| event.provider_id == created.provider_id)
            {
                break;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), sees_the_event)
        .await
        .expect("helper A does not show the event of helper B within 10 s after storeChanged");
}

/// Turns a new all-day event into a timed one with `zone` and gives the fetched event.
async fn make_timed(backend: &EventKitBackend, calendar: &TemporaryCalendar, zone: &str) -> Event {
    let title = format!("agendr live timed in '{zone}'");
    let days = EventTimeInput::all_day(DAY, DAY.tomorrow().unwrap()).unwrap();
    let all_day = backend
        .create_event(draft(&calendar.id, &title, days))
        .await
        .unwrap();
    assert!(all_day.all_day, "{all_day:?}");
    let (start, end) = (utc("2027-03-10T09:00:00Z"), utc("2027-03-10T10:00:00Z"));
    let mut update = draft(
        &calendar.id,
        &title,
        EventTimeInput::timed(start, end).unwrap(),
    );
    update.id.clone_from(&all_day.provider_id);
    update.occurrence_id = Some(all_day.id.clone());
    update.occurrence_start = Some(all_day.start);
    update.occurrence_calendar_id = Some(calendar.id.clone());
    update.time_zone = zone.into();
    let updated = backend
        .update_event(
            update,
            EventSpan::ThisEvent,
            AlarmMutation::Preserve,
            EventTimeMutation::ReplaceLegacy,
        )
        .await
        .unwrap();
    let fetched = fetch(backend, calendar)
        .await
        .into_iter()
        .find(|event| event.provider_id == all_day.provider_id)
        .expect("the fetch misses the updated event");
    for event in [&updated, &fetched] {
        assert!(!event.all_day, "{event:?}");
        assert_eq!((event.start, event.end), (start, end), "{event:?}");
        assert_eq!(
            event.time_zone_provenance,
            TimeZoneProvenance::ExplicitEvent,
            "the event stays floating: {event:?}"
        );
    }
    fetched
}

// An all-day event has no zone. When it becomes timed, it takes the zone of the request, or the
// machine zone for an empty zone, and does not stay floating.
#[tokio::test]
#[ignore = "touches the real calendars; run `just live-test`"]
async fn all_day_event_takes_a_zone_when_it_becomes_timed() {
    let Some(service) = live_service() else {
        return;
    };
    let backend = connect(&service).await;
    if !has_full_access(&backend).await {
        return;
    }
    let Some(calendar) = TemporaryCalendar::create(&backend, &service).await else {
        return;
    };
    let requested = make_timed(&backend, &calendar, "Europe/Berlin").await;
    assert_eq!(requested.time_zone, "Europe/Berlin");
    let machine = make_timed(&backend, &calendar, "").await;
    assert_eq!(
        machine.time_zone,
        local_time::zone_name(&TimeZone::system())
    );
}

// On an all-day event, the end setter of `EventKit` reads the exclusive end as the last day.
// Without the helper fix, the moved event ends one day late.
#[tokio::test]
#[ignore = "touches the real calendars; run `just live-test`"]
async fn all_day_event_moves_to_the_requested_dates() {
    let Some(service) = live_service() else {
        return;
    };
    let backend = connect(&service).await;
    if !has_full_access(&backend).await {
        return;
    }
    let Some(calendar) = TemporaryCalendar::create(&backend, &service).await else {
        return;
    };
    let title = "agendr live all-day move";
    let days = EventTimeInput::all_day(DAY, DAY.tomorrow().unwrap()).unwrap();
    let created = backend
        .create_event(draft(&calendar.id, title, days))
        .await
        .unwrap();
    let (start_date, end_date_exclusive) = (date(2027, 3, 15), date(2027, 3, 17));
    let mut update = draft(
        &calendar.id,
        title,
        EventTimeInput::all_day(start_date, end_date_exclusive).unwrap(),
    );
    update.id.clone_from(&created.provider_id);
    update.occurrence_id = Some(created.id.clone());
    update.occurrence_start = Some(created.start);
    update.occurrence_calendar_id = Some(calendar.id.clone());
    let updated = backend
        .update_event(
            update,
            EventSpan::ThisEvent,
            AlarmMutation::Preserve,
            EventTimeMutation::ReplaceAllDay {
                start_date,
                end_date_exclusive,
            },
        )
        .await
        .unwrap();
    let fetched = fetch(&backend, &calendar)
        .await
        .into_iter()
        .find(|event| event.provider_id == created.provider_id)
        .expect("the fetch misses the moved event");
    for event in [&updated, &fetched] {
        assert!(event.all_day, "{event:?}");
        assert_eq!(
            (event.all_day_start_date, event.all_day_end_date_exclusive),
            (Some(start_date), Some(end_date_exclusive)),
            "{event:?}"
        );
    }
}
