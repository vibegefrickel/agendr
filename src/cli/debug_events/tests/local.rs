use super::{EVENTS_ON_THE_DAY, day_and_provider, diagnostic_cache, event_ids_below, sorted};
use crate::cli::debug_events::local_layers::{
    TimelineRectangle, print_local_layers, print_timeline_rectangles, renderer_rectangles,
};
use crate::cli::debug_events::{DiagnosticDay, day_range_in, event_kind};
use agendr::{
    app::{App, Zoom},
    config::Config,
    hit_test::ScreenRect,
    model::{AuthorizationStatus, Snapshot},
};
use jiff::{SignedDuration, Timestamp};

#[tokio::test]
async fn diagnostic_day_contains_timed_and_all_day_events() {
    let (_dir, _cache, events, _calendars, clock, date) = diagnostic_cache().await;
    let zone = clock.zone();
    let (start, end) = day_range_in(&zone, date).unwrap();
    let next_date = date.tomorrow().unwrap();
    let day = DiagnosticDay {
        clock,
        date,
        next_date,
        start,
        end,
    };

    let timed = events
        .iter()
        .find(|event| event.id == "mock-review")
        .unwrap();
    assert!(day.contains(timed));
    assert_eq!(event_kind(timed), "timed");

    let all_day = events
        .iter()
        .find(|event| event.id == "mock-all-day-one")
        .unwrap();
    assert!(day.contains(all_day));
    assert_eq!(event_kind(all_day), "trusted-all-day");

    let legacy = events
        .iter()
        .find(|event| event.id == "mock-all-day-legacy")
        .unwrap();
    assert_eq!(event_kind(legacy), "legacy-all-day");

    let mut outside = timed.clone();
    outside.start = end + SignedDuration::from_hours(1);
    outside.end = outside.start + SignedDuration::from_hours(1);
    assert!(!day.contains(&outside));
}

#[tokio::test]
async fn print_local_layers_reports_the_count_of_every_layer() {
    let (_dir, cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let (day, _) = day_and_provider(clock, date);
    let mut out = Vec::new();
    print_local_layers(&mut out, &Config::default(), &cache, &day).unwrap();
    let text = String::from_utf8(out).unwrap();

    // The renderer draws a timed event as one segment per 15-minute row. The three timed events
    // of 30, 60 and 90 minutes give 2 + 4 + 6 segments. The report merges the segments of each
    // event into one rectangle. Thus the count matches the overlap placements, and each height
    // covers the full event.
    let expected = "Event pipeline diagnostic: 2026-09-10 (local day)
Local transport range: [2026-09-09T22:00:00+00:00 , 2026-09-10T22:00:00+00:00)

Layer                         Count
-------------------------------------
Cache rows (direct SQLite)     6
Snapshot events                6
Calendar-enabled events        6 (before filter: 6)
visible_events Day             6
Agenda candidates for day      6
Timed timeline items           3
Timed overlap placements       3
All-day items                  3
Rendered timed rectangles      3
Day cache coverage             complete
Missing cache ranges           0

Renderer-aligned timed rectangles:
  title=Team stand-up | lane=0/1 | x=8 y=9 width=151 height=2 | in-bounds=true
  title=Architecture review | lane=0/1 | x=8 y=25 width=151 height=4 | in-bounds=true
  title=Gym | lane=0/1 | x=8 y=45 width=151 height=6 | in-bounds=true

Cached events touching 2026-09-10:
";
    assert!(text.starts_with(expected), "{text}");
    assert_eq!(
        sorted(event_ids_below(&text, "Cached events touching 2026-09-10:")),
        EVENTS_ON_THE_DAY
    );
}

#[tokio::test]
async fn print_local_layers_lists_the_missing_range_of_an_empty_cache() {
    let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
    let dir = tempfile::tempdir().unwrap();
    let cache = agendr::cache::Cache::open(dir.path().join("cache.sqlite3")).unwrap();
    let (day, _) = day_and_provider(clock, date);
    let mut out = Vec::new();
    print_local_layers(&mut out, &Config::default(), &cache, &day).unwrap();
    let text = String::from_utf8(out).unwrap();

    let expected = "Cache rows (direct SQLite)     0
Snapshot events                0
Calendar-enabled events        0 (before filter: 0)
visible_events Day             0
Agenda candidates for day      0
Timed timeline items           0
Timed overlap placements       0
All-day items                  0
Rendered timed rectangles      0
Day cache coverage             incomplete
Missing cache ranges           1
  missing [2026-09-09T22:00:00+00:00 , 2026-09-10T22:00:00+00:00)

Renderer-aligned timed rectangles:
  unavailable (timeline geometry was not produced)

Cached events touching 2026-09-10:
";
    assert!(text.ends_with(expected), "{text}");
}

#[tokio::test]
async fn print_timeline_rectangles_handles_empty_and_nonempty() {
    let mut out = Vec::new();
    print_timeline_rectangles(&mut out, &[]).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "\nRenderer-aligned timed rectangles:\n  unavailable (timeline geometry was not produced)\n"
    );

    let rectangle = TimelineRectangle {
        title: "Meeting".into(),
        lane: 0,
        lanes: 1,
        rect: Some(ScreenRect::new(10, 20, 30, 40)),
        in_bounds: true,
    };
    let clipped = TimelineRectangle {
        title: "Clipped".into(),
        lane: 1,
        lanes: 2,
        rect: None,
        in_bounds: false,
    };
    let mut out = Vec::new();
    print_timeline_rectangles(&mut out, &[rectangle, clipped]).unwrap();
    assert_eq!(
        String::from_utf8(out).unwrap(),
        "
Renderer-aligned timed rectangles:
  title=Meeting | lane=0/1 | x=10 y=20 width=30 height=40 | in-bounds=true
  title=Clipped | lane=1/2 | rectangle=clipped | in-bounds=false
"
    );
}

#[tokio::test]
async fn renderer_rectangles_returns_empty_when_view_is_not_day() {
    let (_dir, _cache, events, _calendars, clock, date) = diagnostic_cache().await;
    let snapshot = Snapshot {
        calendars: vec![],
        events,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Timestamp::now()),
    };
    let mut app = App::with_clock(Config::default(), snapshot, clock);
    app.zoom = Zoom::Days(7);
    app.active_date = date;
    let visible = app.visible_events();
    let (timed, all_day, rectangles) = renderer_rectangles(&app, &visible, &[]);
    assert_eq!(timed, 0);
    assert_eq!(all_day, 0);
    assert!(rectangles.is_empty());
}
