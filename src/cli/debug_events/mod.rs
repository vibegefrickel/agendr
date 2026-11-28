//! `agendr debug-events`: follows the events of one local day through each layer, from
//! `EventKit` and the cache to the renderer.

mod local_layers;
mod provider_layers;

use super::{DebugEventsArgs, output::CommandOutput};
use agendr::{
    app::Clock,
    cache::Cache,
    config::Config,
    model::{CalendarInfo, Event as CalendarEvent, instant, local_time},
};
use anyhow::{Context, Result};
use jiff::{Timestamp, civil::Date, tz::TimeZone};
use local_layers::print_local_layers;
use provider_layers::{connect_backend, print_provider_layers, refresh_provider_range};
use std::io::{self, Write};

/// The diagnosed local day. Each report layer filters with it, so that the layers count the
/// same events.
#[derive(Clone)]
struct DiagnosticDay {
    /// The clock of the diagnostic. Its zone gives the day range, the printed times and the
    /// zone of the app layers. Thus the report and the TUI layers use one zone.
    clock: Clock,
    date: Date,
    next_date: Date,
    start: Timestamp,
    end: Timestamp,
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
    start_date: Date,
    end_date: Date,
    start: Timestamp,
    end: Timestamp,
}

impl ProviderRange {
    /// Gives the instants of a range with an exclusive end date, so that the fetch stops at the
    /// start of the end date.
    fn in_zone(zone: &TimeZone, start_date: Date, end_date: Date) -> Result<Self> {
        Ok(Self {
            start_date,
            end_date,
            start: day_range_in(zone, start_date)?.0,
            end: day_range_in(zone, end_date)?.0,
        })
    }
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
        None => date
            .tomorrow()
            .ok()
            .context("debug date has no successor")?,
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

async fn run_debug_events(
    config: &Config,
    cache: &Cache,
    date: Date,
    provider_start_date: Date,
    provider_end_date: Date,
    use_mock: bool,
    refresh_cache: bool,
) -> Result<()> {
    // The system clock, because the diagnostic shows the days that the TUI shows.
    let clock = Clock::System;
    let zone = clock.zone();
    let (start, end) = day_range_in(&zone, date)?;
    let next_date = date
        .tomorrow()
        .ok()
        .context("debug date has no successor")?;
    let day = DiagnosticDay {
        clock,
        date,
        next_date,
        start,
        end,
    };
    let provider = ProviderRange::in_zone(&zone, provider_start_date, provider_end_date)?;
    let mut out = CommandOutput::unlocked();
    print_local_layers(&mut out, config, cache, &day)?;
    let Some(backend) = connect_backend(&mut out, config, use_mock).await? else {
        return Ok(());
    };
    if !print_provider_layers(&mut out, backend.as_ref(), &day, provider).await? {
        return Ok(());
    }
    if refresh_cache {
        refresh_provider_range(&mut out, backend, cache, &day, provider).await?;
    }
    Ok(())
}

/// Takes the time zone as a parameter, so a test can use a zone with a DST gap at midnight.
fn day_range_in(zone: &TimeZone, date: Date) -> Result<(Timestamp, Timestamp)> {
    let midnight = |day: Date| {
        local_time::start_of_day(zone, day)
            .map(|midnight| midnight.timestamp())
            .with_context(|| format!("local midnight of {day} does not exist"))
    };
    let next_date = date
        .tomorrow()
        .ok()
        .context("debug date has no successor")?;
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

fn print_event_diagnostic(
    out: &mut impl Write,
    events: &[CalendarEvent],
    calendars: &[CalendarInfo],
    zone: &TimeZone,
) -> io::Result<()> {
    for event in events {
        let calendar = calendars
            .iter()
            .find(|calendar| calendar.id == event.calendar_id)
            .map_or("unknown calendar", |calendar| calendar.title.as_str());
        let all_day_range = event
            .all_day_date_range()
            .map_or_default(|(start, end)| format!(" [{start}, {end})"));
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
            instant::rfc3339(event.start),
            event
                .start
                .to_zoned_datetime(zone.clone())
                .strftime("%Y-%m-%d %H:%M %:z"),
            instant::rfc3339(event.end),
            event
                .end
                .to_zoned_datetime(zone.clone())
                .strftime("%Y-%m-%d %H:%M %:z"),
            recurrence,
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
