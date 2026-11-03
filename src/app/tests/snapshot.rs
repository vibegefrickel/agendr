use super::*;

fn recurring_occurrences(source: &Event) -> Vec<Event> {
    (1..=5)
        .map(|index| {
            let mut event = source.clone();
            event.id = format!("A{index}");
            event.start = source.start + Duration::days(i64::from(index - 1));
            event.end = event.start + Duration::minutes(30);
            event
        })
        .collect()
}

#[tokio::test]
async fn mutation_response_identity_is_preferred_after_a_split_snapshot() {
    let (mut app, _) = app_with_mock_events().await;
    let occurrences = recurring_occurrences(&app.snapshot.events[0]);
    app.snapshot.events = occurrences.clone();
    app.view = View::Agenda;
    app.selected_event = 2;
    let mut replacement = occurrences[2].clone();
    replacement.id = "B3".into();
    let mut refreshed = vec![occurrences[0].clone(), occurrences[1].clone(), replacement];
    for (index, occurrence) in occurrences.iter().enumerate().skip(3) {
        let mut event = occurrence.clone();
        event.id = format!("B{}", index + 1);
        refreshed.push(event);
    }

    let draft = EventDraft::new(occurrences[2].calendar_id.clone(), app.active_date);
    let session = dispatch_session(
        &mut app,
        EventMutation::Update {
            event: draft,
            span: EventSpan::FutureEvents,
            recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
            alarms: crate::model::AlarmMutation::Preserve,
            time_mutation: crate::model::EventTimeMutation::Preserve,
        },
    );
    app.apply_update(WorkerUpdate::MutationSucceeded {
        session,
        effect: MutationEffect::Updated {
            event_id: "B3".into(),
            before_interval: (occurrences[2].start, occurrences[2].end),
            after_interval: (occurrences[2].start, occurrences[2].end),
            recurrence_scope: Some(RecurrenceMutationScope::FutureEvents),
        },
    });
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: refreshed,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert_eq!(app.selected_event_ref().unwrap().id, "B3");
}

#[tokio::test]
async fn removed_recurring_selection_clears_focus_and_closes_details() {
    let (mut app, _) = app_with_mock_events().await;
    let occurrences = recurring_occurrences(&app.snapshot.events[0]);
    app.snapshot.events = occurrences.clone();
    app.view = View::Agenda;
    app.selected_event = 2;
    app.enter_modal(Modal::Details { scroll: 0 });
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: occurrences[..2].to_vec(),
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert_eq!(app.mode(), Mode::Normal);
    assert!(app.selected_event_ref().is_none());
}

#[tokio::test]
async fn empty_snapshot_clears_a_deleted_recurring_selection_safely() {
    let (mut app, _) = app_with_mock_events().await;
    app.snapshot.events = recurring_occurrences(&app.snapshot.events[0]);
    app.view = View::Agenda;
    app.selected_event = 2;
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: vec![],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert!(app.selected_event_ref().is_none());
    assert_eq!(app.selected_event, usize::MAX);
}

#[test]
fn backend_updates_do_not_reset_interaction_state() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.view = View::Month;
    app.active_date = NaiveDate::from_ymd_opt(2030, 10, 1).unwrap();
    app.selected_event = 3;
    app.timeline_start_minute = 600;
    app.sidebar_visible = true;
    open_search(&mut app, "planning");

    app.apply_update(WorkerUpdate::BackendState(BackendState::Restarting));

    assert_eq!(app.backend.state, BackendState::Restarting);
    assert_eq!(app.view, View::Month);
    assert_eq!(
        app.active_date,
        NaiveDate::from_ymd_opt(2030, 10, 1).unwrap()
    );
    assert_eq!(app.selected_event, 3);
    assert_eq!(app.timeline_start_minute, 600);
    assert!(app.sidebar_visible);
    assert_eq!(app.query_list().unwrap().query, "planning");
}

#[tokio::test]
async fn snapshot_refresh_preserves_the_selected_event_id() {
    let backend = crate::backend::MockBackend::seeded();
    let calendars = backend.calendars().await.unwrap();
    let events = backend
        .events(
            Utc::now() - Duration::days(7),
            Utc::now() + Duration::days(7),
            &[],
        )
        .await
        .unwrap();
    let snapshot = Snapshot {
        calendars,
        events: events.clone(),
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    };
    let mut app = App::new(Config::default(), snapshot);
    app.selected_event = 1;
    let selected_id = app.selected_event_ref().unwrap().id.clone();

    let mut refreshed = events;
    refreshed.reverse();
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: refreshed,
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));

    assert_eq!(app.selected_event_ref().unwrap().id, selected_id);
}

#[tokio::test]
async fn refresh_removal_clears_selection_instead_of_reusing_its_index() {
    let (mut app, _) = app_with_mock_events().await;
    app.view = View::Day;
    let date = app.snapshot.events[0].display_start_date_in(&app.clock.zone());
    app.active_date = date;
    let mut selected = app.snapshot.events[0].clone();
    selected.id = "selected-to-remove".into();
    let mut neighbour = selected.clone();
    neighbour.id = "unrelated-neighbour".into();
    neighbour.start += Duration::minutes(15);
    neighbour.end += Duration::minutes(15);
    app.snapshot.events = vec![selected, neighbour.clone()];
    app.selected_event = 0;
    app.apply_update(WorkerUpdate::BackendState(BackendState::Restarting));
    app.apply_update(WorkerUpdate::BackendState(BackendState::Connected));
    app.apply_update(WorkerUpdate::Snapshot(Snapshot {
        calendars: app.snapshot.calendars.clone(),
        events: vec![neighbour],
        authorization: AuthorizationStatus::FullAccess,
        updated_at: Some(Utc::now()),
    }));
    assert!(app.selected_event_ref().is_none());
    assert_ne!(app.selected_event, 0);
}
