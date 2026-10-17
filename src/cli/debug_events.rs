//! The `carl debug-events` event-pipeline diagnostic for one local calendar day.

use super::output::CommandOutput;
use anyhow::{Context, Result};
use carl::{
    app::{App, View},
    backend::{CalendarBackend, EventKitBackend, MockBackend},
    cache::Cache,
    config::Config,
    hit_test::{CalendarHitGeometry, ScreenRect},
    layout::{PositionedItem, item_for_day, layout_overlaps},
    model::{CalendarInfo, Event as CalendarEvent, FetchRequest, InstantRange},
    range::{RangeLoader, RangePriority, RangeReason, RangeRequest},
    ui,
};
use chrono::{DateTime, Local, NaiveDate, NaiveTime, TimeZone, Utc};
use ratatui::layout::Rect;
use std::{
    collections::BTreeMap,
    io::{self, Write},
    sync::Arc,
};

/// The diagnosed local day, kept together so each report layer filters the same way.
#[derive(Clone, Copy)]
struct DiagnosticDay {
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

pub(crate) async fn run_from_args(
    args: &[String],
    config: &Config,
    cache: &Cache,
    use_mock: bool,
) -> Result<()> {
    let date = args
        .get(1)
        .context("usage: carl debug-events YYYY-MM-DD [--mock]")?
        .parse::<NaiveDate>()
        .context("debug date must use YYYY-MM-DD")?;
    let parse_range_date = |flag: &str| -> Result<Option<NaiveDate>> {
        let Some(index) = args.iter().position(|arg| arg == flag) else {
            return Ok(None);
        };
        args.get(index + 1)
            .with_context(|| format!("{flag} requires YYYY-MM-DD"))?
            .parse::<NaiveDate>()
            .with_context(|| format!("{flag} must use YYYY-MM-DD"))
            .map(Some)
    };
    let provider_start_date = parse_range_date("--range-start")?.unwrap_or(date);
    let provider_end_date = match parse_range_date("--range-end")? {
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
        args.iter().any(|arg| arg == "--refresh"),
    )
    .await
}

fn local_day_range(date: NaiveDate) -> Result<(DateTime<Utc>, DateTime<Utc>)> {
    day_range_in(&Local, date)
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
            event
                .start
                .with_timezone(&Local)
                .format("%Y-%m-%d %H:%M %Z"),
            event.end.to_rfc3339(),
            event.end.with_timezone(&Local).format("%Y-%m-%d %H:%M %Z"),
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
    let (start, end) = local_day_range(date)?;
    let (provider_start, _) = local_day_range(provider_start_date)?;
    let (_, provider_end) = local_day_range(provider_end_date)?;
    let next_date = date.succ_opt().context("debug date has no successor")?;
    let day = DiagnosticDay {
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
    let mut day_app = App::new(config.clone(), snapshot.clone());
    day_app.view = View::Day;
    day_app.active_date = date;
    let visible_day = day_app.visible_events();
    let day_items = visible_day
        .iter()
        .enumerate()
        .filter(|(_, event)| !event.all_day)
        .filter_map(|(index, event)| item_for_day(index, event.start, event.end, false, date))
        .collect::<Vec<_>>();
    let timeline_items = layout_overlaps(&day_items);
    let (timed_rectangles, all_day_rectangles, timeline_rectangles) =
        renderer_rectangles(&day_app, &visible_day, &timeline_items);
    let mut agenda_app = App::new(config.clone(), snapshot);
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
    print_event_diagnostic(out, &cache_rows, &day_app.snapshot.calendars)?;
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
    print_event_diagnostic(out, &provider_day, &calendars)?;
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
    use super::day_range_in;
    use chrono::{NaiveDate, NaiveTime, TimeZone as _};
    use chrono_tz::America::Santiago;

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
}
