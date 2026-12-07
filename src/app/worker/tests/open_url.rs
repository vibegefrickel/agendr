use super::*;

#[tokio::test]
async fn delete_reports_the_cache_error_instead_of_a_missing_identity() {
    let (worker, mut receiver, directory) = failing_metadata_worker(false);
    // A second connection drops a table, so `load_snapshot` fails.
    rusqlite::Connection::open(directory.path().join("cache.db"))
        .unwrap()
        .execute_batch("DROP TABLE events;")
        .unwrap();
    worker
        .delete_event(7, "mock-review".into(), EventSpan::ThisEvent, None)
        .await;
    let failure = std::iter::from_fn(|| receiver.try_recv().ok())
        .find_map(|update| match update {
            WorkerUpdate::MutationFailed { session: 7, error } => Some(error),
            _ => None,
        })
        .expect("the delete must fail");
    assert!(
        failure.starts_with(
            "Unable to delete event: calendar service is unavailable: local cache could not be read"
        ),
        "{failure}"
    );
    assert!(!failure.contains("provider identity"), "{failure}");
}

#[test]
fn the_link_check_reads_only_the_scheme_before_the_first_colon() {
    let checks = [
        ("https://example.com:8443/room", true),
        ("Mailto:team@example.com", true),
        ("http:", true),
        ("https", false),
        ("example.com/https:", false),
        ("httpx://example.com", false),
        ("", false),
    ]
    .map(|(url, _)| (url, is_openable_link(url)));
    assert_eq!(
        checks,
        [
            ("https://example.com:8443/room", true),
            ("Mailto:team@example.com", true),
            ("http:", true),
            ("https", false),
            ("example.com/https:", false),
            ("httpx://example.com", false),
            ("", false),
        ]
    );
}
