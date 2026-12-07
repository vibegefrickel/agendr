use super::*;

#[tokio::test]
async fn the_visibility_toggle_reports_a_cache_error_and_sends_no_snapshot() {
    let (worker, mut receiver, directory) = failing_metadata_worker(false);
    drop_cache_table(&directory, "calendars");
    worker
        .handle_command(WorkerCommand::SetCalendarEnabled("work".into(), false))
        .await;
    assert_eq!(
        describe(&drain_updates(&mut receiver)),
        ["Error(\"no such table: calendars\")"]
    );
}

#[tokio::test]
async fn a_calendar_change_sends_its_result_and_then_the_reloaded_calendar_list() {
    let (worker, mut receiver, _directory) = failing_metadata_worker(false);
    worker
        .handle_command(WorkerCommand::RenameCalendar(RenameCalendarRequest {
            calendar_id: "work".into(),
            title: "Office".into(),
        }))
        .await;
    let updates = drain_updates(&mut receiver);
    let [
        WorkerUpdate::CalendarRenameSucceeded(renamed),
        WorkerUpdate::Snapshot(snapshot),
    ] = updates.as_slice()
    else {
        panic!("{:?}", describe(&updates));
    };
    assert_eq!(
        (renamed.id.as_str(), renamed.title.as_str()),
        ("work", "Office")
    );
    assert_eq!(
        snapshot
            .calendars
            .iter()
            .find(|calendar| calendar.id == "work")
            .map(|calendar| calendar.title.as_str()),
        Some("Office")
    );
}

#[tokio::test]
async fn a_sequence_runs_its_calendar_changes_in_order() {
    let (worker, mut receiver, _directory) = failing_metadata_worker(false);
    worker
        .handle_command(WorkerCommand::Sequence(vec![
            WorkerCommand::RenameCalendar(RenameCalendarRequest {
                calendar_id: "work".into(),
                title: "Office".into(),
            }),
            WorkerCommand::SetCalendarColor(SetCalendarColorRequest {
                calendar_id: "work".into(),
                color: "#CC2222".into(),
            }),
        ]))
        .await;
    let updates = drain_updates(&mut receiver);
    let [
        WorkerUpdate::CalendarRenameSucceeded(renamed),
        WorkerUpdate::Snapshot(_),
        WorkerUpdate::CalendarColorSucceeded(colored),
        WorkerUpdate::Snapshot(snapshot),
    ] = updates.as_slice()
    else {
        panic!("{:?}", describe(&updates));
    };
    assert_eq!(renamed.title, "Office");
    assert_eq!(
        (colored.title.as_str(), colored.color.as_str()),
        ("Office", "#CC2222")
    );
    assert!(
        snapshot
            .calendars
            .iter()
            .any(|calendar| calendar.id == "work" && calendar.color == "#CC2222")
    );
}

#[tokio::test]
async fn a_failed_calendar_change_sends_the_calendar_error_of_the_manager() {
    let cases: [(fn() -> BackendError, CalendarError); 3] = [
        (
            || BackendError::Calendar(CalendarError::ReadOnly),
            CalendarError::ReadOnly,
        ),
        (
            || BackendError::PermissionDenied,
            CalendarError::PermissionDenied,
        ),
        (
            || BackendError::Unsupported("color".into()),
            CalendarError::Unsupported,
        ),
    ];
    for (error, expected) in cases {
        let (worker, mut receiver, _directory) = worker_on(FailingMetadataBackend {
            change_error: Some(error),
            ..FailingMetadataBackend::new(false)
        });
        worker
            .handle_command(WorkerCommand::CreateCalendar(CreateCalendarRequest {
                title: "Created".into(),
                color: "#336699".into(),
                source_id: "mock-work".into(),
            }))
            .await;
        worker
            .handle_command(WorkerCommand::RenameCalendar(RenameCalendarRequest {
                calendar_id: "work".into(),
                title: "Renamed".into(),
            }))
            .await;
        worker
            .handle_command(WorkerCommand::SetCalendarColor(SetCalendarColorRequest {
                calendar_id: "work".into(),
                color: "#336699".into(),
            }))
            .await;
        worker
            .handle_command(WorkerCommand::DeleteCalendar(DeleteCalendarRequest {
                calendar_id: "calendar-delete-test".into(),
            }))
            .await;
        // The delete sends no saving state, because the UI shows its own deleting state.
        assert_eq!(
            describe(&drain_updates(&mut receiver)),
            [
                format!("CalendarCreateFailed({expected:?})"),
                format!("CalendarRenameFailed({expected:?})"),
                format!("CalendarColorFailed({expected:?})"),
                format!("CalendarDeleteFailed({expected:?})"),
            ]
        );
    }
}

#[tokio::test]
async fn a_calendar_change_with_an_unknown_result_says_so_and_reloads_the_calendars() {
    let timeout: fn() -> BackendError = || BackendError::Timeout("createCalendar".into());
    let cases = [
        (timeout, "calendar service timed out: createCalendar"),
        (
            || BackendError::HelperExited,
            "calendar service helper exited",
        ),
    ];
    for (error, text) in cases {
        let (worker, mut receiver, _directory) = worker_on(FailingMetadataBackend {
            change_error: Some(error),
            ..FailingMetadataBackend::new(false)
        });
        worker
            .handle_command(WorkerCommand::CreateCalendar(CreateCalendarRequest {
                title: "Created".into(),
                color: "#336699".into(),
                source_id: "mock-work".into(),
            }))
            .await;
        assert_eq!(
            describe(&drain_updates(&mut receiver)),
            [
                "CalendarCreateFailed(Internal)".to_owned(),
                format!(
                    "Error(\"The calendar change has an unknown result ({text}). agendr loads the \
                     calendars again\")"
                ),
                "Snapshot([])".to_owned(),
            ]
        );
        // The reload stored the calendar list of the helper.
        let calendars = worker.backend.calendars().await.unwrap();
        assert_eq!(
            worker.cache.load_snapshot().unwrap().calendars.len(),
            calendars.len()
        );
    }
}

#[tokio::test]
async fn a_calendar_change_with_an_unwritable_cache_names_the_local_refresh() {
    let (worker, mut receiver, directory) = failing_metadata_worker(false);
    drop_cache_table(&directory, "calendars");
    worker
        .handle_command(WorkerCommand::RenameCalendar(RenameCalendarRequest {
            calendar_id: "work".into(),
            title: "Office".into(),
        }))
        .await;
    let updates = drain_updates(&mut receiver);
    let [
        WorkerUpdate::CalendarRenameSucceeded(renamed),
        WorkerUpdate::Error(_),
    ] = updates.as_slice()
    else {
        panic!("{:?}", describe(&updates));
    };
    assert_eq!(
        (renamed.id.as_str(), renamed.title.as_str()),
        ("work", "Office")
    );
    assert_eq!(
        describe(&updates[1..]),
        [
            "Error(\"Calendar renamed, but local metadata refresh failed: no such table: calendars\")"
        ]
    );
}

#[tokio::test]
async fn the_open_url_command_refuses_a_link_without_a_web_or_mail_scheme() {
    let (worker, mut receiver, _directory) = failing_metadata_worker(false);
    worker
        .handle_command(WorkerCommand::OpenUrl("ftp://example.com/agenda".into()))
        .await;
    assert_eq!(
        describe(&drain_updates(&mut receiver)),
        ["Error(\"agendr opens only http, https and mailto links\")"]
    );
}

#[tokio::test]
async fn the_visibility_toggle_saves_the_choice_and_sends_the_new_snapshot() {
    let (worker, mut receiver, _directory) = failing_metadata_worker(false);
    worker.synchronize(OutsideCoverage::Forget).await;
    drain_updates(&mut receiver);
    let enabled = |snapshot: &Snapshot| {
        snapshot
            .calendars
            .iter()
            .map(|calendar| (calendar.id.clone(), calendar.enabled))
            .collect::<Vec<_>>()
    };
    let expected = |work: bool| {
        [
            ("work", work),
            ("calendar-delete-test", true),
            ("holidays", true),
            ("shared", true),
            ("personal", true),
        ]
        .map(|(id, enabled)| (id.to_owned(), enabled))
        .to_vec()
    };
    for work in [false, true] {
        worker
            .handle_command(WorkerCommand::SetCalendarEnabled("work".into(), work))
            .await;
        let updates = drain_updates(&mut receiver);
        let [WorkerUpdate::Snapshot(snapshot)] = updates.as_slice() else {
            panic!(
                "the toggle must send one snapshot: {:?}",
                describe(&updates)
            );
        };
        assert_eq!(enabled(snapshot), expected(work));
        assert_eq!(
            enabled(&worker.cache.load_snapshot().unwrap()),
            expected(work)
        );
    }
}
