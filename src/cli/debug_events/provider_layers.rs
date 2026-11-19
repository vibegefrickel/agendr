//! The `EventKit` layers and the `--refresh` sync.

use super::{DiagnosticDay, ProviderRange, print_event_diagnostic};
use agendr::{
    backend::{CalendarBackend, EventKitBackend, MockBackend},
    cache::Cache,
    config::Config,
    model::{Event as CalendarEvent, FetchRequest, InstantRange, instant},
    range::{RangeLoader, RangePriority, RangeReason, RangeRequest},
};
use anyhow::Result;
use std::{
    collections::BTreeMap,
    io::{self, Write},
    sync::Arc,
};

/// Opens the provider. If `EventKit` is not available, the report ends after the local layers.
pub(super) async fn connect_backend(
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

/// Reports the `EventKit` layers. If a provider call fails, it returns `false`.
pub(super) async fn print_provider_layers(
    out: &mut impl Write,
    backend: &dyn CalendarBackend,
    day: &DiagnosticDay,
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
                // The same request as the startup sync: a wide UTC range without the calendar
                // dates of one day.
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
    print_event_diagnostic(out, &provider_day, &calendars, &day.clock.zone())?;
    Ok(true)
}

/// Lists occurrence IDs that `EventKit` reuses for different instants.
pub(super) fn print_provider_identities(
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
                    instant::rfc3339(event.start),
                    instant::rfc3339(event.end),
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

pub(super) fn duplicate_occurrence_ids(
    events: &[CalendarEvent],
) -> BTreeMap<String, Vec<&CalendarEvent>> {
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

/// Runs the `--refresh` sync and shows the cache layers it changed.
pub(super) async fn refresh_provider_range(
    out: &mut impl Write,
    backend: Arc<dyn CalendarBackend>,
    cache: &Cache,
    day: &DiagnosticDay,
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
