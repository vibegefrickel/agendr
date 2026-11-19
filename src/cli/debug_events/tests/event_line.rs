use super::diagnostic_cache;
use crate::cli::debug_events::print_event_diagnostic;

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
        &clock.zone(),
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
