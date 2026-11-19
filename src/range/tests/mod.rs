use jiff::{SignedDuration, Timestamp};
mod loading;
mod logging;
mod long_refresh;

use super::*;
use crate::backend::MockBackend;
use crate::model::Event;

/// A range request for `[start, end)` without calendar-date intent.
fn request(start: Timestamp, end: Timestamp) -> RangeRequest {
    RangeRequest {
        id: 5,
        start,
        end,
        all_day_range: None,
        reason: RangeReason::VisibleWeek,
        priority: RangePriority::Interactive,
    }
}

/// A loader whose backend fails each call with `reason`.
fn offline_loader(cache: &Cache, reason: &str) -> RangeLoader {
    RangeLoader::new(
        Arc::new(crate::backend::OfflineBackend::new(reason)),
        cache.clone(),
    )
}

/// Two occurrences with the same ID on two days, so that each log line has a reason.
async fn two_days_of_events() -> Vec<Event> {
    let template = MockBackend::seeded()
        .events(
            Timestamp::now() - SignedDuration::from_hours(7 * 24),
            Timestamp::now() + SignedDuration::from_hours(7 * 24),
            &[],
        )
        .await
        .unwrap()
        .into_iter()
        .find(|event| !event.all_day)
        .unwrap();
    [
        ("Selected day", "2026-10-17T09:00:00Z"),
        ("Other day", "2026-10-18T09:00:00Z"),
    ]
    .into_iter()
    .map(|(title, start)| {
        let mut event = template.clone();
        "duplicate".clone_into(&mut event.id);
        title.clone_into(&mut event.title);
        event.start = start.parse().unwrap();
        event.end = event.start + SignedDuration::from_hours(1);
        event
    })
    .collect()
}
