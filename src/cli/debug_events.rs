//! The `carl debug-events` event-pipeline diagnostic for one local calendar day.

use super::{DebugEventsArgs, output::CommandOutput};
use anyhow::{Context, Result};
use carl::{
    app::{App, Clock, ClockZone, View},
    backend::{CalendarBackend, EventKitBackend, MockBackend},
    cache::Cache,
    config::Config,
    hit_test::{CalendarHitGeometry, ScreenRect},
    layout::{PositionedItem, item_for_day_in, layout_overlaps},
    model::{CalendarInfo, Event as CalendarEvent, FetchRequest, InstantRange},
    range::{RangeLoader, RangePriority, RangeReason, RangeRequest},
    ui,
};
use chrono::{DateTime, NaiveDate, NaiveTime, TimeZone, Utc};
use ratatui::layout::Rect;
use std::{
    collections::BTreeMap,
    io::{self, Write},
    sync::Arc,
};

/// The diagnosed local day, kept together so each report layer filters the same way.
#[derive(Clone, Copy)]
struct DiagnosticDay {
    /// The clock of the diagnostic. Its zone gives the day range, the printed times and the
    /// zone of the app layers, so that the report and the TUI layers use one zone.
    clock: Clock,
    date: NaiveDate,
    next_date: NaiveDate,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

impl DiagnosticDay {
    /// Applies the all-day date rule or the timed instant rule, as the renderers do.
    fn contains(&self, event: &CalendarEvent) -> bool {
        if event.all_day_date_range().is_some() {
            event.all_day_intersects_dates(self.date, self.next_date)
        } else {
            event.start < self.end && event.end > self.start
        }
    }
}

/// The provider fetch window, which can be wider than the diagnosed day.
#[derive(Clone, Copy)]
struct ProviderRange {
    start_date: NaiveDate,
    end_date: NaiveDate,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

/// A timed event placement, so the report can compare layout lanes with drawn rectangles.
struct TimelineRectangle {
    title: String,
    lane: u16,
    lanes: u16,
    rect: Option<ScreenRect>,
    in_bounds: bool,
}

/// Turns the parsed options into the provider range, because clap cannot compare two options.
pub(crate) async fn run(
    options: &DebugEventsArgs,
    config: &Config,
    cache: &Cache,
    use_mock: bool,
) -> Result<()> {
    let date = options.date;
    let provider_start_date = options.range_start.unwrap_or(date);
    let provider_end_date = match options.range_end {
        Some(end_date) => end_date,
        None => date.succ_opt().context("debug date has no successor")?,
    };
    if provider_end_date <= provider_start_date {
        anyhow::bail!("--range-end must be after --range-start");
    }
    run_debug_events(
        config,
        cache,
        date,
        provider_start_date,
        provider_end_date,
        use_mock,
        options.refresh,
    )
    .await
}

/// Takes the time zone as a parameter, so a test can use a zone with a DST gap at midnight.
fn day_range_in<Zone: TimeZone>(
    zone: &Zone,
    date: NaiveDate,
) -> Result<(DateTime<Utc>, DateTime<Utc>)> {
    let midnight = |day: NaiveDate| {
        zone.from_local_datetime(&day.and_time(NaiveTime::MIN))
            .earliest()
            .map(|midnight| midnight.with_timezone(&Utc))
            .with_context(|| format!("local midnight of {day} does not exist"))
    };
    let next_date = date.succ_opt().context("debug date has no successor")?;
    Ok((midnight(date)?, midnight(next_date)?))
}

fn event_kind(event: &CalendarEvent) -> &'static str {
    if event.all_day_date_range().is_some() {
        "trusted-all-day"
    } else if event.all_day {
        "legacy-all-day"
    } else {
        "timed"
    }
}

fn duplicate_occurrence_ids(events: &[CalendarEvent]) -> BTreeMap<String, Vec<&CalendarEvent>> {
    let mut occurrences = BTreeMap::<String, Vec<&CalendarEvent>>::new();
    for event in events {
        occurrences.entry(event.id.clone()).or_default().push(event);
    }
    occurrences.retain(|_, events| {
        events
            .windows(2)
            .any(|pair| pair[0].start != pair[1].start || pair[0].end != pair[1].end)
    });
    occurrences
}

fn print_event_diagnostic(
    out: &mut impl Write,
    events: &[CalendarEvent],
    calendars: &[CalendarInfo],
    zone: ClockZone,
) -> io::Result<()> {
    for event in events {
        let calendar = calendars
            .iter()
            .find(|calendar| calendar.id == event.calendar_id)
            .map_or("unknown calendar", |calendar| calendar.title.as_str());
        let all_day_range = event
            .all_day_date_range()
            .map(|(start, end)| format!(" [{start}, {end})"))
            .unwrap_or_default();
        let recurrence = match (event.has_recurrence, event.is_detached) {
            (true, true) => " recurring detached",
            (true, false) => " recurring",
            (false, true) => " detached occurrence",
            (false, false) => "",
        };
        let title = event.title.replace(['\n', '\r'], " ");
        writeln!(
            out,
            "  id={} | provider_id={} | series_id={} | title={} | calendar={} ({}) | kind={}{} | start={} ({}) | end={} ({}){}",
            event.id,
            event.provider_id.as_deref().unwrap_or("unavailable"),
            event.series_id.as_deref().unwrap_or("unavailable"),
            title,
            event.calendar_id,
            calendar,
            event_kind(event),
            all_day_range,
            event.start.to_rfc3339(),
            event.start.with_timezone(&zone).format("%Y-%m-%d %H:%M %Z"),
            event.end.to_rfc3339(),
            event.end.with_timezone(&zone).format("%Y-%m-%d %H:%M %Z"),
            recurrence,
        )?;
    }
    Ok(())
}

async fn run_debug_events(
    config: &Config,
    cache: &Cache,
    date: NaiveDate,
    provider_start_date: NaiveDate,
    provider_end_date: NaiveDate,
    use_mock: bool,
    refresh_cache: bool,
) -> Result<()> {
    // The system clock, because the diagnostic shows the days that the TUI shows.
    let clock = Clock::System;
    let zone = clock.zone();
    let (start, end) = day_range_in(&zone, date)?;
    let (provider_start, _) = day_range_in(&zone, provider_start_date)?;
    let (_, provider_end) = day_range_in(&zone, provider_end_date)?;
    let next_date = date.succ_opt().context("debug date has no successor")?;
    let day = DiagnosticDay {
        clock,
        date,
        next_date,
        start,
        end,
    };
    let provider = ProviderRange {
        start_date: provider_start_date,
        end_date: provider_end_date,
        start: provider_start,
        end: provider_end,
    };
    let mut out = CommandOutput::unlocked();
    print_local_layers(&mut out, config, cache, day)?;
    let Some(backend) = connect_backend(&mut out, config, use_mock).await? else {
        return Ok(());
    };
    if !print_provider_layers(&mut out, backend.as_ref(), day, provider).await? {
        return Ok(());
    }
    if refresh_cache {
        refresh_provider_range(&mut out, backend, cache, day, provider).await?;
    }
    Ok(())
}

/// Reports the cache, snapshot and renderer layers, which need no `EventKit` connection.
fn print_local_layers(
    out: &mut impl Write,
    config: &Config,
    cache: &Cache,
    day: DiagnosticDay,
) -> Result<()> {
    let DiagnosticDay {
        date, start, end, ..
    } = day;
    let snapshot = cache.load_snapshot().context("loading cached snapshot")?;
    let cache_rows = cache.events_intersecting_diagnostic_day(start, end, date, day.next_date)?;
    let snapshot_day = snapshot
        .events
        .iter()
        .filter(|event| day.contains(event))
        .count();
    let mut day_app = App::with_clock(config.clone(), snapshot.clone(), day.clock);
    day_app.view = View::Day;
    day_app.active_date = date;
    let visible_day = day_app.visible_events();
    let day_items = visible_day
        .iter()
        .enumerate()
        .filter(|(_, event)| !event.all_day)
        .filter_map(|(index, event)| {
            item_for_day_in(
                &day.clock.zone(),
                index,
                event.start,
                event.end,
                false,
                date,
            )
        })
        .collect::<Vec<_>>();
    let timeline_items = layout_overlaps(&day_items);
    let (timed_rectangles, all_day_rectangles, timeline_rectangles) =
        renderer_rectangles(&day_app, &visible_day, &timeline_items);
    let mut agenda_app = App::with_clock(config.clone(), snapshot, day.clock);
    agenda_app.view = View::Agenda;
    agenda_app.active_date = date;
    let agenda_day = agenda_app
        .visible_events()
        .into_iter()
        .filter(|event| day.contains(event))
        .count();
    let enabled_before_filter = cache_rows.len();
    let enabled_after_filter = visible_day.len();
    let coverage = cache.range_is_fetched(start, end)?;
    let missing_ranges = cache.missing_ranges(start, end)?;

    writeln!(out, "Event pipeline diagnostic: {date} (local day)")?;
    writeln!(
        out,
        "Local transport range: [{} , {})",
        start.to_rfc3339(),
        end.to_rfc3339()
    )?;
    writeln!(out, "\nLayer                         Count")?;
    writeln!(out, "-------------------------------------")?;
    writeln!(out, "Cache rows (direct SQLite)     {}", cache_rows.len())?;
    writeln!(out, "Snapshot events                {snapshot_day}")?;
    writeln!(
        out,
        "Calendar-enabled events        {enabled_after_filter} (before filter: {enabled_before_filter})"
    )?;
    writeln!(out, "visible_events Day             {}", visible_day.len())?;
    writeln!(out, "Agenda candidates for day      {agenda_day}")?;
    writeln!(out, "Timed timeline items           {}", day_items.len())?;
    writeln!(
        out,
        "Timed overlap placements       {}",
        timeline_items.len()
    )?;
    writeln!(out, "All-day items                  {all_day_rectangles}")?;
    writeln!(out, "Rendered timed rectangles      {timed_rectangles}")?;
    writeln!(
        out,
        "Day cache coverage             {}",
        if coverage { "complete" } else { "incomplete" }
    )?;
    writeln!(
        out,
        "Missing cache ranges           {}",
        missing_ranges.len()
    )?;
    for range in &missing_ranges {
        writeln!(
            out,
            "  missing [{} , {})",
            range.start.to_rfc3339(),
            range.end.to_rfc3339()
        )?;
    }

    print_timeline_rectangles(out, &timeline_rectangles)?;

    writeln!(out, "\nCached events touching {date}:")?;
    print_event_diagnostic(
        out,
        &cache_rows,
        &day_app.snapshot.calendars,
        day.clock.zone(),
    )?;
    Ok(())
}

/// Lays out the day view at a fixed size, so the report shows what the renderer draws.
fn renderer_rectangles(
    day_app: &App,
    visible_day: &[&CalendarEvent],
    timeline_items: &[PositionedItem],
) -> (usize, usize, Vec<TimelineRectangle>) {
    let geometry = ui::calendar_hit_geometry(day_app, Rect::new(0, 0, 160, 60));
    let Some(CalendarHitGeometry::Day(geometry)) = geometry else {
        return (0, 0, Vec::new());
    };
    let timed = geometry
        .event_regions
        .iter()
        .filter(|region| {
            day_app
                .snapshot
                .events
                .iter()
                .find(|event| event.id == region.event_id)
                .is_some_and(|event| !event.all_day)
        })
        .count();
    let rectangles = timeline_items
        .iter()
        .map(|positioned| {
            let event = visible_day[positioned.event_index];
            let rect = geometry
                .event_regions
                .iter()
                .find(|region| region.event_id == event.id)
                .map(|region| region.rect);
            let in_bounds = rect.is_some_and(|rect| {
                rect.width > 0
                    && rect.height > 0
                    && rect.x >= geometry.timed_area.x
                    && rect.x.saturating_add(rect.width)
                        <= geometry
                            .timed_area
                            .x
                            .saturating_add(geometry.timed_area.width)
                    && rect.y >= geometry.timed_area.y
                    && rect.y.saturating_add(rect.height)
                        <= geometry
                            .timed_area
                            .y
                            .saturating_add(geometry.timed_area.height)
            });
            TimelineRectangle {
                title: event.title.replace(['\n', '\r'], " "),
                lane: positioned.column,
                lanes: positioned.columns,
                rect,
                in_bounds,
            }
        })
        .collect::<Vec<_>>();
    (
        timed,
        geometry.event_regions.len().saturating_sub(timed),
        rectangles,
    )
}

/// Shows clipped placements apart from drawn ones, because clipping hides events.
fn print_timeline_rectangles(
    out: &mut impl Write,
    rectangles: &[TimelineRectangle],
) -> io::Result<()> {
    writeln!(out, "\nRenderer-aligned timed rectangles:")?;
    if rectangles.is_empty() {
        writeln!(out, "  unavailable (timeline geometry was not produced)")?;
        return Ok(());
    }
    for rectangle in rectangles {
        let TimelineRectangle {
            title,
            lane,
            lanes,
            rect,
            in_bounds,
        } = rectangle;
        match rect {
            Some(rect) => writeln!(
                out,
                "  title={title} | lane={lane}/{lanes} | x={} y={} width={} height={} | in-bounds={in_bounds}",
                rect.x, rect.y, rect.width, rect.height,
            )?,
            None => writeln!(
                out,
                "  title={title} | lane={lane}/{lanes} | rectangle=clipped | in-bounds=false"
            )?,
        }
    }
    Ok(())
}

/// Opens the provider; an unreachable `EventKit` ends the report after the local layers.
async fn connect_backend(
    out: &mut impl Write,
    config: &Config,
    use_mock: bool,
) -> io::Result<Option<Arc<dyn CalendarBackend>>> {
    if use_mock {
        return Ok(Some(Arc::new(MockBackend::seeded())));
    }
    match EventKitBackend::connect(config.service_path.as_deref()).await {
        Ok(backend) => Ok(Some(Arc::new(backend))),
        Err(error) => {
            writeln!(
                out,
                "\nEventKit response              unavailable ({error})"
            )?;
            Ok(None)
        }
    }
}

/// Reports the `EventKit` layers and returns `false` when a provider call fails.
async fn print_provider_layers(
    out: &mut impl Write,
    backend: &dyn CalendarBackend,
    day: DiagnosticDay,
    provider: ProviderRange,
) -> io::Result<bool> {
    let date = day.date;
    let authorization = backend.authorization_status().await;
    match &authorization {
        Ok(status) => writeln!(out, "\nEventKit authorization          {status:?}")?,
        Err(error) => writeln!(
            out,
            "\nEventKit authorization          unavailable ({error})"
        )?,
    }
    let calendars = match backend.calendars().await {
        Ok(calendars) => calendars,
        Err(error) => {
            writeln!(out, "EventKit response              unavailable ({error})")?;
            return Ok(false);
        }
    };
    let calendar_ids = calendars
        .iter()
        .map(|calendar| calendar.id.clone())
        .collect::<Vec<_>>();
    let provider_events = match backend
        .fetch_events(
            FetchRequest {
                // This intentionally mirrors startup synchronization: a broad
                // instant range without a local-day all-day predicate.
                instant_range: InstantRange {
                    start: provider.start,
                    end: provider.end,
                },
                all_day_range: None,
            },
            &calendar_ids,
        )
        .await
    {
        Ok(events) => events,
        Err(error) => {
            writeln!(out, "EventKit response              unavailable ({error})")?;
            return Ok(false);
        }
    };
    let provider_day = provider_events
        .iter()
        .filter(|event| day.contains(event))
        .cloned()
        .collect::<Vec<_>>();
    print_provider_identities(out, &provider_events, provider)?;
    writeln!(out, "\nEventKit events touching {date}:")?;
    print_event_diagnostic(out, &provider_day, &calendars, day.clock.zone())?;
    Ok(true)
}

/// Lists occurrence IDs that `EventKit` reuses for different instants.
fn print_provider_identities(
    out: &mut impl Write,
    provider_events: &[CalendarEvent],
    provider: ProviderRange,
) -> io::Result<()> {
    let duplicates = duplicate_occurrence_ids(provider_events);
    writeln!(
        out,
        "\nEventKit response              {} events in [{} , {})",
        provider_events.len(),
        provider.start_date,
        provider.end_date
    )?;
    writeln!(
        out,
        "EventKit unique IDs            {}",
        provider_events.len().saturating_sub(
            duplicates
                .values()
                .map(|events| events.len() - 1)
                .sum::<usize>(),
        )
    )?;
    if duplicates.is_empty() {
        writeln!(out, "EventKit duplicate occurrence IDs none")?;
    } else {
        writeln!(out, "EventKit duplicate occurrence identities:")?;
        for (id, occurrences) in duplicates {
            writeln!(out, "  id={id}:")?;
            for event in occurrences {
                writeln!(
                    out,
                    "    start={} end={} provider_id={} series_id={} calendar={} title={}",
                    event.start.to_rfc3339(),
                    event.end.to_rfc3339(),
                    event.provider_id.as_deref().unwrap_or("unavailable"),
                    event.series_id.as_deref().unwrap_or("unavailable"),
                    event.calendar_id,
                    event.title.replace(['\n', '\r'], " "),
                )?;
            }
        }
    }
    Ok(())
}

/// Runs the `--refresh` sync and shows the cache layers it changed.
async fn refresh_provider_range(
    out: &mut impl Write,
    backend: Arc<dyn CalendarBackend>,
    cache: &Cache,
    day: DiagnosticDay,
    provider: ProviderRange,
) -> Result<()> {
    let ProviderRange {
        start_date: provider_start_date,
        end_date: provider_end_date,
        ..
    } = provider;
    let snapshot = RangeLoader::new(backend, cache.clone())
        .refresh_range(RangeRequest {
            id: 0,
            start: provider.start,
            end: provider.end,
            all_day_range: None,
            reason: RangeReason::BackgroundRefresh,
            priority: RangePriority::Background,
        })
        .await
        .map_err(anyhow::Error::msg)?;
    let refreshed =
        cache.events_intersecting_diagnostic_day(day.start, day.end, day.date, day.next_date)?;
    writeln!(
        out,
        "\nAuthoritative cache refresh     completed for [{provider_start_date} , {provider_end_date})"
    )?;
    writeln!(out, "Cache rows after refresh        {}", refreshed.len())?;
    writeln!(
        out,
        "Snapshot events after refresh   {}",
        snapshot
            .events
            .iter()
            .filter(|event| day.contains(event))
            .count()
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        DiagnosticDay, ProviderRange, TimelineRectangle, day_range_in, duplicate_occurrence_ids,
        event_kind, print_event_diagnostic, print_local_layers, print_provider_identities,
        print_provider_layers, print_timeline_rectangles, refresh_provider_range,
        renderer_rectangles,
    };
    use carl::{
        app::{App, Clock, View},
        backend::{CalendarBackend, MockBackend, OfflineBackend},
        config::Config,
        hit_test::ScreenRect,
        model::{AuthorizationStatus, Event as CalendarEvent, Snapshot},
    };
    use chrono::{Duration, NaiveDate, NaiveTime, TimeZone, Utc};
    use chrono_tz::{America::Santiago, Europe::Berlin};
    use std::sync::Arc;

    #[test]
    fn day_range_reports_an_error_when_local_midnight_is_in_a_dst_gap() {
        // Chile moves the clocks from 00:00 to 01:00 on the first Sunday after 2 September.
        let change_day = NaiveDate::from_ymd_opt(2026, 9, 6).unwrap();
        assert!(
            Santiago
                .from_local_datetime(&change_day.and_time(NaiveTime::MIN))
                .earliest()
                .is_none(),
            "the test day must have no local midnight"
        );

        let error = day_range_in(&Santiago, change_day).unwrap_err();

        assert_eq!(
            error.to_string(),
            "local midnight of 2026-09-06 does not exist"
        );
    }

    #[test]
    fn day_range_reports_an_error_when_the_next_midnight_is_in_a_dst_gap() {
        let day_before = NaiveDate::from_ymd_opt(2026, 9, 5).unwrap();

        let error = day_range_in(&Santiago, day_before).unwrap_err();

        assert_eq!(
            error.to_string(),
            "local midnight of 2026-09-06 does not exist"
        );
    }

    async fn diagnostic_cache() -> (
        tempfile::TempDir,
        carl::cache::Cache,
        Vec<CalendarEvent>,
        Vec<carl::model::CalendarInfo>,
        Clock,
        NaiveDate,
    ) {
        let zone = &Berlin;
        let date = NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
        let instant = zone
            .from_local_datetime(&date.and_hms_opt(10, 0, 0).unwrap())
            .single()
            .unwrap();
        let clock = Clock::Fixed(instant);
        let backend = MockBackend::seeded_at_in(zone, date);
        let calendars = backend.calendars().await.unwrap();
        let start = Utc.with_ymd_and_hms(2026, 9, 1, 0, 0, 0).unwrap();
        let end = Utc.with_ymd_and_hms(2026, 9, 30, 0, 0, 0).unwrap();
        let events = backend.events(start, end, &[]).await.unwrap();
        let dir = tempfile::tempdir().unwrap();
        let cache = carl::cache::Cache::open(dir.path().join("cache.sqlite3")).unwrap();
        cache.save_calendars(&calendars).unwrap();
        cache.replace_events(start, end, &events).unwrap();
        cache
            .save_authorization(AuthorizationStatus::FullAccess)
            .unwrap();
        (dir, cache, events, calendars, clock, date)
    }

    #[tokio::test]
    async fn diagnostic_day_contains_timed_and_all_day_events() {
        let (_dir, _cache, events, _calendars, clock, date) = diagnostic_cache().await;
        let zone = clock.zone();
        let (start, end) = day_range_in(&zone, date).unwrap();
        let next_date = date.succ_opt().unwrap();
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
        outside.start = end + Duration::hours(1);
        outside.end = outside.start + Duration::hours(1);
        assert!(!day.contains(&outside));
    }

    #[tokio::test]
    async fn duplicate_occurrence_ids_groups_same_id_with_different_times() {
        let (_dir, _cache, events, _calendars, _clock, _date) = diagnostic_cache().await;
        let template = events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap();
        let first = template.clone();
        let mut second = template.clone();
        second.start = first.start + Duration::hours(1);
        second.end = second.start + Duration::hours(1);

        let occurrences = [first, second];
        let duplicates = duplicate_occurrence_ids(&occurrences);
        assert_eq!(duplicates.len(), 1);
        assert_eq!(duplicates.values().next().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn duplicate_occurrence_ids_ignores_repeated_identical_occurrences() {
        let (_dir, _cache, events, _calendars, _clock, _date) = diagnostic_cache().await;
        let review = events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap();
        let occurrences = [review.clone(), review.clone()];
        assert!(duplicate_occurrence_ids(&occurrences).is_empty());
    }

    /// Gives the diagnosed day and a provider range of that one day.
    fn day_and_provider(clock: Clock, date: NaiveDate) -> (DiagnosticDay, ProviderRange) {
        let (start, end) = day_range_in(&clock.zone(), date).unwrap();
        let next_date = date.succ_opt().unwrap();
        let day = DiagnosticDay {
            clock,
            date,
            next_date,
            start,
            end,
        };
        let provider = ProviderRange {
            start_date: date,
            end_date: next_date,
            start,
            end,
        };
        (day, provider)
    }

    /// Gives a provider range of three days from `date`, wider than the diagnosed day.
    fn three_day_provider(clock: Clock, date: NaiveDate) -> ProviderRange {
        let end_date = date + Duration::days(3);
        let zone = clock.zone();
        ProviderRange {
            start_date: date,
            end_date,
            start: day_range_in(&zone, date).unwrap().0,
            end: day_range_in(&zone, end_date).unwrap().0,
        }
    }

    /// Gives the event IDs of the event lines below `header`, in the order of the report.
    fn event_ids_below<'text>(text: &'text str, header: &str) -> Vec<&'text str> {
        text.lines()
            .skip_while(|line| *line != header)
            .skip(1)
            .map_while(|line| line.strip_prefix("  id="))
            .filter_map(|line| line.split(" | ").next())
            .collect()
    }

    /// The mock events that touch 2026-09-10 in Berlin, sorted by ID.
    const EVENTS_ON_THE_DAY: [&str; 6] = [
        "mock-all-day-multi",
        "mock-all-day-one",
        "mock-all-day-shifted",
        "mock-gym",
        "mock-review",
        "mock-standup",
    ];

    fn sorted(mut ids: Vec<&str>) -> Vec<&str> {
        ids.sort_unstable();
        ids
    }

    #[tokio::test]
    async fn print_event_diagnostic_writes_one_full_line_per_event() {
        let (_dir, _cache, events, calendars, clock, _date) = diagnostic_cache().await;
        let find = |id: &str| events.iter().find(|event| event.id == id).unwrap().clone();
        let review = find("mock-review");
        let mut recurring = review.clone();
        recurring.id = "recurring".into();
        recurring.has_recurrence = true;
        let mut detached = review.clone();
        detached.id = "detached".into();
        detached.is_detached = true;
        detached.provider_id = None;
        detached.series_id = Some("series".into());
        let mut both = recurring.clone();
        both.id = "both".into();
        both.is_detached = true;
        both.calendar_id = "removed".into();
        both.title = "Two\nlines".into();
        let all_day = find("mock-all-day-one");

        let mut out = Vec::new();
        print_event_diagnostic(
            &mut out,
            &[review, recurring, detached, both, all_day],
            &calendars,
            clock.zone(),
        )
        .unwrap();

        let times = "start=2026-09-10T11:00:00+00:00 (2026-09-10 13:00 +02:00) \
                     | end=2026-09-10T12:00:00+00:00 (2026-09-10 14:00 +02:00)";
        let review = "title=Architecture review | calendar=work (Work) | kind=timed";
        let expected = [
            format!(
                "  id=mock-review | provider_id=mock-review | series_id=unavailable | {review} | {times}"
            ),
            format!(
                "  id=recurring | provider_id=mock-review | series_id=unavailable | {review} | {times} recurring"
            ),
            format!(
                "  id=detached | provider_id=unavailable | series_id=series | {review} | {times} detached occurrence"
            ),
            format!(
                "  id=both | provider_id=mock-review | series_id=unavailable | title=Two lines \
                 | calendar=removed (unknown calendar) | kind=timed | {times} recurring detached"
            ),
            "  id=mock-all-day-one | provider_id=mock-all-day-one | series_id=unavailable \
             | title=All-day fixture | calendar=personal (Personal) \
             | kind=trusted-all-day [2026-09-10, 2026-09-11) \
             | start=2026-09-10T00:00:00+00:00 (2026-09-10 02:00 +02:00) \
             | end=2026-09-11T00:00:00+00:00 (2026-09-11 02:00 +02:00)"
                .to_owned(),
        ];
        let text = String::from_utf8(out).unwrap();
        assert_eq!(text.lines().collect::<Vec<_>>(), expected);
    }

    #[tokio::test]
    async fn print_local_layers_reports_the_count_of_every_layer() {
        let (_dir, cache, _events, _calendars, clock, date) = diagnostic_cache().await;
        let (day, _) = day_and_provider(clock, date);
        let mut out = Vec::new();
        print_local_layers(&mut out, &Config::default(), &cache, day).unwrap();
        let text = String::from_utf8(out).unwrap();

        // The renderer draws a timed event as one segment per 15-minute row. The rendered count
        // is 2 + 4 + 6 segments for the 30, 60 and 90 minutes of the three timed events.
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
Rendered timed rectangles      12
Day cache coverage             complete
Missing cache ranges           0

Renderer-aligned timed rectangles:
  title=Team stand-up | lane=0/1 | x=8 y=9 width=151 height=1 | in-bounds=true
  title=Architecture review | lane=0/1 | x=8 y=25 width=151 height=1 | in-bounds=true
  title=Gym | lane=0/1 | x=8 y=45 width=151 height=1 | in-bounds=true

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
        let cache = carl::cache::Cache::open(dir.path().join("cache.sqlite3")).unwrap();
        let (day, _) = day_and_provider(clock, date);
        let mut out = Vec::new();
        print_local_layers(&mut out, &Config::default(), &cache, day).unwrap();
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
    async fn print_provider_layers_reports_mock_backend_events() {
        let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
        let (day, _) = day_and_provider(clock, date);
        let provider = three_day_provider(clock, date);
        let backend = MockBackend::seeded_at_in(&Berlin, date);
        let mut out = Vec::new();
        assert!(
            print_provider_layers(&mut out, &backend, day, provider)
                .await
                .unwrap()
        );
        let text = String::from_utf8(out).unwrap();

        let expected = "
EventKit authorization          FullAccess

EventKit response              8 events in [2026-09-10 , 2026-09-13)
EventKit unique IDs            8
EventKit duplicate occurrence IDs none

EventKit events touching 2026-09-10:
";
        assert!(text.starts_with(expected), "{text}");
        assert_eq!(
            sorted(event_ids_below(
                &text,
                "EventKit events touching 2026-09-10:"
            )),
            EVENTS_ON_THE_DAY
        );
    }

    #[tokio::test]
    async fn print_provider_layers_stops_when_the_provider_is_unavailable() {
        let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
        let (day, provider) = day_and_provider(clock, date);
        let backend = OfflineBackend::new("no helper");
        let mut out = Vec::new();
        assert!(
            !print_provider_layers(&mut out, &backend, day, provider)
                .await
                .unwrap()
        );
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "
EventKit authorization          unavailable (calendar service is unavailable: no helper)
EventKit response              unavailable (calendar service is unavailable: no helper)
"
        );
    }

    #[tokio::test]
    async fn print_provider_identities_lists_duplicate_occurrences() {
        let (_dir, _cache, events, _calendars, clock, date) = diagnostic_cache().await;
        let (_, provider) = day_and_provider(clock, date);
        let template = events
            .iter()
            .find(|event| event.id == "mock-review")
            .unwrap();
        let mut moved = template.clone();
        moved.start = template.start + Duration::hours(1);
        moved.end = moved.start + Duration::hours(1);
        moved.title = "Moved\nreview".into();
        let gym = events.iter().find(|event| event.id == "mock-gym").unwrap();

        let mut out = Vec::new();
        print_provider_identities(&mut out, &[template.clone(), gym.clone(), moved], provider)
            .unwrap();

        assert_eq!(
            String::from_utf8(out).unwrap(),
            "
EventKit response              3 events in [2026-09-10 , 2026-09-11)
EventKit unique IDs            2
EventKit duplicate occurrence identities:
  id=mock-review:
    start=2026-09-10T11:00:00+00:00 end=2026-09-10T12:00:00+00:00 provider_id=mock-review series_id=unavailable calendar=work title=Architecture review
    start=2026-09-10T12:00:00+00:00 end=2026-09-10T13:00:00+00:00 provider_id=mock-review series_id=unavailable calendar=work title=Moved review
"
        );
    }

    #[tokio::test]
    async fn print_provider_identities_reports_no_duplicates() {
        let (_dir, _cache, events, _calendars, clock, date) = diagnostic_cache().await;
        let (_, provider) = day_and_provider(clock, date);
        let mut out = Vec::new();
        print_provider_identities(&mut out, &events[..2], provider).unwrap();
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "
EventKit response              2 events in [2026-09-10 , 2026-09-11)
EventKit unique IDs            2
EventKit duplicate occurrence IDs none
"
        );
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
            updated_at: Some(Utc::now()),
        };
        let mut app = App::with_clock(Config::default(), snapshot, clock);
        app.view = View::Week;
        app.active_date = date;
        let visible = app.visible_events();
        let (timed, all_day, rectangles) = renderer_rectangles(&app, &visible, &[]);
        assert_eq!(timed, 0);
        assert_eq!(all_day, 0);
        assert!(rectangles.is_empty());
    }

    #[tokio::test]
    async fn refresh_provider_range_fills_an_empty_cache() {
        let (_dir, _cache, _events, _calendars, clock, date) = diagnostic_cache().await;
        let dir = tempfile::tempdir().unwrap();
        let cache = carl::cache::Cache::open(dir.path().join("cache.sqlite3")).unwrap();
        let (day, _) = day_and_provider(clock, date);
        let provider = three_day_provider(clock, date);
        let rows = || {
            cache
                .events_intersecting_diagnostic_day(day.start, day.end, day.date, day.next_date)
                .unwrap()
        };
        assert!(rows().is_empty());

        let backend = Arc::new(MockBackend::seeded_at_in(&Berlin, date));
        let mut out = Vec::new();
        refresh_provider_range(&mut out, backend, &cache, day, provider)
            .await
            .unwrap();

        assert_eq!(
            String::from_utf8(out).unwrap(),
            "
Authoritative cache refresh     completed for [2026-09-10 , 2026-09-13)
Cache rows after refresh        6
Snapshot events after refresh   6
"
        );
        let cached = rows();
        assert_eq!(
            sorted(cached.iter().map(|event| event.id.as_str()).collect()),
            EVENTS_ON_THE_DAY
        );
    }
}
