//! Opt-in deterministic performance audit for cache-backed UI paths.
//!
//! This deliberately uses local fixtures rather than an `EventKit` account, so
//! it can be run on CI or during release qualification without reading or
//! mutating a user's calendars:
//!
//! `cargo test --test performance_audit -- --ignored --nocapture`

#![expect(
    unused_crate_dependencies,
    reason = "an integration test links every dependency of the package and uses only some"
)]

use agendr::{
    app::{App, Zoom},
    cache::Cache,
    config::Config,
    hit_test::CalendarHitTarget,
    model::{
        AuthorizationStatus, Availability, CalendarInfo, CalendarPermissions, Event,
        InvitationStatus, Snapshot, TimeZoneProvenance,
    },
    ui,
};
use chrono::{Duration, NaiveDate, Utc};
use ratatui::{Terminal, backend::TestBackend, layout::Rect};
use std::time::Instant;
use tempfile::tempdir;

fn calendar() -> CalendarInfo {
    CalendarInfo {
        id: "audit".into(),
        source_id: "audit-source".into(),
        permissions: CalendarPermissions {
            can_create_events: true,
            can_modify_events: true,
            can_modify_metadata: true,
            can_delete: true,
        },
        title: "Audit".into(),
        account: "Local".into(),
        provider: "Mock".into(),
        color: "#336699".into(),
        is_writable: true,
        enabled: true,
    }
}

#[expect(
    clippy::unwrap_used,
    reason = "test fixture: the date is a valid constant and every hour is below 24"
)]
fn events(count: usize) -> Vec<Event> {
    let start_date = NaiveDate::from_ymd_opt(2026, 9, 1).unwrap();
    (0..count)
        .map(|index| {
            let start = (start_date + Duration::days((index % 42) as i64))
                .and_hms_opt((index % 24) as u32, 0, 0)
                .unwrap()
                .and_utc();
            Event {
                id: format!("audit-{index}"),
                provider_id: Some(format!("audit-{index}")),
                series_id: None,
                calendar_id: "audit".into(),
                title: format!("Audit event {index}"),
                start,
                end: start + Duration::minutes(45),
                all_day: false,
                all_day_start_date: None,
                all_day_end_date_exclusive: None,
                location: "Berlin".into(),
                notes: "audit fixture".into(),
                url: String::new(),
                time_zone: "Europe/Berlin".into(),
                time_zone_provenance: TimeZoneProvenance::ExplicitEvent,
                availability: Availability::Busy,
                organizer: None,
                attendees: vec![],
                alarms: vec![],
                recurrence: vec![],
                // These represent already-expanded provider instances. The UI
                // consumes those as ordinary cached events.
                has_recurrence: index % 3 == 0,
                is_detached: false,
                invitation_status: InvitationStatus::Unknown,
            }
        })
        .collect()
}

fn snapshot(events: Vec<Event>) -> Snapshot {
    Snapshot {
        calendars: vec![calendar()],
        events,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }
}

/// The frame area of the full-frame measurements.
const FRAME_AREA: Rect = Rect::new(0, 0, 160, 48);

/// Runs the steps of one event loop frame: the viewport sync, the draw and the hit geometry.
fn full_frame(app: &mut App, terminal: &mut Terminal<TestBackend>) {
    let (_, view) = ui::sync_timeline_viewport(app, FRAME_AREA);
    terminal
        .draw(|frame| ui::draw_view(frame, app, &view))
        .unwrap();
    assert!(ui::calendar_hit_geometry_of(app, &view).is_some());
}

/// Runs one frame as before the shared `FrameView`: the draw and the hit geometry ignore the
/// view of the sync and compute the visible events and the layouts again.
fn recomputing_frame(app: &mut App, terminal: &mut Terminal<TestBackend>) {
    ui::sync_timeline_viewport(app, FRAME_AREA);
    terminal.draw(|frame| ui::draw(frame, app)).unwrap();
    assert!(ui::calendar_hit_geometry(app, FRAME_AREA).is_some());
}

/// Measures 100 frames of one kind and reports the time of all of them.
fn measure_frames(
    app: &mut App,
    label: &str,
    frame_step: fn(&mut App, &mut Terminal<TestBackend>),
) {
    let mut terminal =
        Terminal::new(TestBackend::new(FRAME_AREA.width, FRAME_AREA.height)).unwrap();
    frame_step(app, &mut terminal);
    elapsed(&format!("{label}, 100 frames"), || {
        for _ in 0..100 {
            frame_step(app, &mut terminal);
        }
    });
}

/// Measures the shared path and the recomputing path of the same state, so that one run gives
/// both numbers.
fn measure_full_frames(app: &mut App, label: &str) {
    measure_frames(app, &format!("{label} recomputing"), recomputing_frame);
    measure_frames(app, &format!("{label} shared"), full_frame);
}

fn render(app: &App) {
    let backend = TestBackend::new(160, 48);
    let mut terminal = Terminal::new(backend).unwrap();
    terminal.draw(|frame| ui::draw(frame, app)).unwrap();
}

#[expect(
    clippy::print_stderr,
    reason = "the ignored release audit reports its timings on stderr"
)]
fn elapsed(label: &str, f: impl FnOnce()) {
    let started = Instant::now();
    f();
    eprintln!("{label}: {:?}", started.elapsed());
}

#[test]
#[ignore = "release-audit measurement; run explicitly with --ignored --nocapture"]
fn measures_local_large_dataset_paths() {
    for count in [1_000, 10_000] {
        let events = events(count);
        let mut app = App::new(Config::default(), snapshot(events.clone()));
        app.active_date = NaiveDate::from_ymd_opt(2026, 9, 15).unwrap();

        elapsed(&format!("{count} visible month"), || {
            assert!(!app.visible_events().is_empty());
        });
        for view in [Zoom::Days(1), Zoom::Days(7), Zoom::Month, Zoom::Agenda] {
            app.zoom = view;
            elapsed(&format!("{count} {view:?} render"), || render(&app));
        }

        app.zoom = Zoom::Year;
        measure_full_frames(&mut app, &format!("{count} year"));
        app.zoom = Zoom::Days(7);
        measure_full_frames(&mut app, &format!("{count} week"));
        let geometry = ui::calendar_hit_geometry(&app, Rect::new(0, 0, 160, 48)).unwrap();
        elapsed(&format!("{count} 1,000 week hit tests"), || {
            for _ in 0..1_000 {
                let _ = geometry.hit_test(40, 20);
            }
        });
        let dragged_id = app.visible_events().first().unwrap().id.clone();
        assert!(app.start_drag_session(
            dragged_id.clone(),
            CalendarHitTarget::ExistingEvent {
                event_id: dragged_id,
            },
        ));
        assert!(app.update_drag_preview(CalendarHitTarget::TimedSlot {
            date: app.active_date,
            minute: 12 * 60,
        }));
        elapsed(&format!("{count} week render with drag preview"), || {
            render(&app);
        });
        measure_full_frames(&mut app, &format!("{count} week with drag preview"));
        app.cancel_drag_session();

        let query = "audit /location:berlin /recurring:true";
        elapsed(&format!("{count} structured search"), || {
            assert!(!app.search_results_for(query).is_empty());
        });
        elapsed(&format!("{count} repeated structured search"), || {
            assert!(!app.search_results_for(query).is_empty());
        });

        let directory = tempdir().unwrap();
        elapsed(&format!("{count} cache open and write"), || {
            let cache = Cache::open(directory.path().join("cache.sqlite3")).unwrap();
            cache.save_calendars(&[calendar()]).unwrap();
            cache
                .replace_events(
                    events.first().unwrap().start - Duration::days(1),
                    events.last().unwrap().end + Duration::days(1),
                    &events,
                )
                .unwrap();
        });
        let cache = Cache::open(directory.path().join("cache.sqlite3")).unwrap();
        elapsed(&format!("{count} cache snapshot"), || {
            assert_eq!(cache.load_snapshot().unwrap().events.len(), count);
        });
        elapsed(&format!("{count} cache text query"), || {
            assert!(!cache.search("audit berlin", 20).unwrap().is_empty());
        });
    }
}
