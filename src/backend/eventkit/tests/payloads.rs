use super::*;

#[test]
fn typed_timed_create_payload_contains_only_instant_time_fields() {
    let mut draft = EventDraft::new(
        "work".into(),
        chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
    );
    draft.time = crate::model::EventTimeInput::timed(
        "2026-09-10T09:00:00Z".parse().unwrap(),
        "2026-09-10T10:00:00Z".parse().unwrap(),
    )
    .unwrap();
    let payload = create_event_payload(&draft).unwrap();
    assert_eq!(payload["time"]["kind"], "timed");
    assert!(payload["time"].get("start").is_some());
    assert!(payload["time"].get("end").is_some());
    assert!(payload.get("start").is_none());
    assert!(payload.get("allDay").is_none());
}

#[test]
fn typed_all_day_create_payload_carries_only_floating_dates() {
    let mut draft = EventDraft::new(
        "work".into(),
        chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
    );
    draft.time = crate::model::EventTimeInput::all_day(
        chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
        chrono::NaiveDate::from_ymd_opt(2026, 9, 13).unwrap(),
    )
    .unwrap();
    let payload = create_event_payload(&draft).unwrap();
    assert_eq!(
        payload["time"],
        json!({
            "kind": "allDay",
            "startDate": "2026-09-10",
            "endDateExclusive": "2026-09-13",
        })
    );
    assert!(!payload.to_string().contains("T00:00:00"));
    assert!(payload.get("start").is_none());
}

#[test]
fn invalid_or_legacy_create_time_does_not_produce_an_ipc_payload() {
    let mut draft = EventDraft::new(
        "work".into(),
        chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap(),
    );
    let date = chrono::NaiveDate::from_ymd_opt(2026, 9, 10).unwrap();
    draft.time = crate::model::EventTimeInput::AllDay {
        start_date: date,
        end_date_exclusive: date,
    };
    assert!(matches!(
        create_event_payload(&draft),
        Err(BackendError::Invalid(_))
    ));
    draft.time = crate::model::EventTimeInput::legacy_all_day_unknown(
        "2026-09-10T00:00:00Z".parse().unwrap(),
        "2026-09-11T00:00:00Z".parse().unwrap(),
    )
    .unwrap();
    assert!(matches!(
        create_event_payload(&draft),
        Err(BackendError::Invalid(_))
    ));
}

#[test]
fn create_payload_rejects_a_zero_length_timed_event() {
    let mut draft = EventDraft::new(
        "work".into(),
        chrono::NaiveDate::from_ymd_opt(2026, 3, 29).unwrap(),
    );
    let instant = "2026-03-29T01:00:00Z".parse().unwrap();
    draft.time = crate::model::EventTimeInput::Timed {
        start: instant,
        end: instant,
    };
    assert!(matches!(
        create_event_payload(&draft),
        Err(BackendError::Invalid(text)) if text == "invalid event time range"
    ));
}

#[test]
fn legacy_update_payload_flattens_the_time_into_start_end_and_all_day() {
    let mut draft = EventDraft::new(
        "work".into(),
        chrono::NaiveDate::from_ymd_opt(2026, 10, 25).unwrap(),
    );
    "Zeitumstellung ⏰".clone_into(&mut draft.title);
    let start: DateTime<Utc> = "2026-10-25T00:30:00Z".parse().unwrap();
    let end: DateTime<Utc> = "2026-10-25T02:30:00Z".parse().unwrap();
    draft.time = crate::model::EventTimeInput::Timed { start, end };
    let payload = legacy_update_event_payload(&draft).unwrap();
    assert!(payload.get("time").is_none(), "{payload}");
    assert_eq!(payload["start"], json!(start));
    assert_eq!(payload["end"], json!(end));
    assert_eq!(payload["allDay"], json!(false));
    assert_eq!(payload["title"], json!("Zeitumstellung ⏰"));

    draft.time = crate::model::EventTimeInput::legacy_all_day_unknown(start, end).unwrap();
    assert_eq!(
        legacy_update_event_payload(&draft).unwrap()["allDay"],
        json!(true)
    );
}

#[test]
fn legacy_update_payload_rejects_a_typed_all_day_time() {
    let mut draft = EventDraft::new(
        "work".into(),
        chrono::NaiveDate::from_ymd_opt(2026, 3, 29).unwrap(),
    );
    draft.time = crate::model::EventTimeInput::AllDay {
        start_date: chrono::NaiveDate::from_ymd_opt(2026, 3, 29).unwrap(),
        end_date_exclusive: chrono::NaiveDate::from_ymd_opt(2026, 3, 30).unwrap(),
    };
    assert!(matches!(
        legacy_update_event_payload(&draft),
        Err(BackendError::Invalid(text)) if text.contains("timeMutation")
    ));
}
