use super::*;
use crate::test_time::{berlin, santiago, utc};
use jiff::{SignedDuration, civil::date};

fn all_day_event_json(start: &str, end: &str) -> serde_json::Value {
    serde_json::json!({
        "id": "all-day-1",
        "calendarId": "calendar-1",
        "title": "All-day",
        "start": "2026-09-09T22:00:00Z",
        "end": "2026-09-12T22:00:00Z",
        "allDay": true,
        "allDayStartDate": start,
        "allDayEndDateExclusive": end,
    })
}

/// A timed event between two local wall-clock times on the given dates.
fn zoned_event(zone: &TimeZone, start: (Date, i8), end: (Date, i8)) -> Event {
    let instant = |(date, hour): (Date, i8)| {
        local_time::resolve(zone, date.at(hour, 0, 0, 0))
            .earliest()
            .unwrap()
            .timestamp()
    };
    let mut event: Event = serde_json::from_value(serde_json::json!({
        "id": "timed-1",
        "calendarId": "calendar-1",
        "title": "Timed",
        "start": "2026-07-15T00:00:00Z",
        "end": "2026-07-15T01:00:00Z",
    }))
    .unwrap();
    event.start = instant(start);
    event.end = instant(end);
    event
}

#[test]
fn all_day_date_metadata_uses_iso_dates_and_requires_a_valid_interval() {
    let event: Event =
        serde_json::from_value(all_day_event_json("2026-09-10", "2026-09-13")).unwrap();
    assert_eq!(
        event.all_day_date_range(),
        Some((date(2026, 9, 10), date(2026, 9, 13),))
    );
    let encoded = serde_json::to_value(&event).unwrap();
    assert_eq!(encoded["allDayStartDate"], "2026-09-10");
    assert_eq!(encoded["allDayEndDateExclusive"], "2026-09-13");

    let invalid: Event =
        serde_json::from_value(all_day_event_json("2026-09-10", "2026-09-10")).unwrap();
    assert_eq!(invalid.all_day_date_range(), None);
}

#[test]
fn legacy_all_day_payload_does_not_guess_date_metadata() {
    let mut payload = all_day_event_json("2026-09-10", "2026-09-11");
    let object = payload.as_object_mut().unwrap();
    object.remove("allDayStartDate");
    object.remove("allDayEndDateExclusive");
    let event: Event = serde_json::from_value(payload).unwrap();
    assert_eq!(event.all_day_start_date, None);
    assert_eq!(event.all_day_end_date_exclusive, None);
    assert_eq!(event.all_day_date_range(), None);
}

#[test]
fn trusted_all_day_membership_is_half_open_and_ignores_legacy_instants() {
    let event: Event =
        serde_json::from_value(all_day_event_json("2026-09-10", "2026-09-13")).unwrap();
    let date = |day| date(2026, 9, day);
    // Pago Pago (UTC-11) moves the date of a morning UTC instant back by one day.
    let zone = TimeZone::get("Pacific/Pago_Pago").unwrap();
    assert!(!event.occurs_on_in(&zone, date(9)));
    assert!(event.occurs_on_in(&zone, date(10)));
    assert!(event.occurs_on_in(&zone, date(11)));
    assert!(event.occurs_on_in(&zone, date(12)));
    assert!(!event.occurs_on_in(&zone, date(13)));
    assert!(event.all_day_intersects_dates(date(10), date(13)));
    assert!(!event.all_day_intersects_dates(date(9), date(10)));
    assert!(event.all_day_intersects_dates(date(10), date(11)));
    assert!(event.all_day_intersects_dates(date(12), date(13)));
    assert!(!event.all_day_intersects_dates(date(13), date(14)));

    let mut alternate_legacy_instants = event.clone();
    alternate_legacy_instants.start = "2026-09-10T04:00:00Z".parse().unwrap();
    alternate_legacy_instants.end = "2026-09-13T03:59:59Z".parse().unwrap();
    assert_eq!(
        alternate_legacy_instants.display_start_date_in(&zone),
        date(10),
        "trusted dates, not compatibility timestamps, define read-side identity"
    );
    assert!(alternate_legacy_instants.occurs_on_in(&zone, date(12)));

    let dst_start = jiff::civil::date(2026, 3, 28);
    let dst_end = jiff::civil::date(2026, 3, 31);
    let dst = Event {
        all_day_start_date: Some(dst_start),
        all_day_end_date_exclusive: Some(dst_end),
        ..event
    };
    assert!(dst.all_day_intersects_dates(
        jiff::civil::date(2026, 3, 30),
        jiff::civil::date(2026, 3, 31),
    ));
}

#[test]
fn invalid_or_missing_all_day_metadata_uses_legacy_compatibility_behavior() {
    let mut invalid: Event =
        serde_json::from_value(all_day_event_json("2026-09-10", "2026-09-10")).unwrap();
    invalid.start = "2026-09-09T22:00:00Z".parse().unwrap();
    invalid.end = "2026-09-10T22:00:00Z".parse().unwrap();
    assert_eq!(invalid.all_day_date_range(), None);
    // 22:00 UTC is 00:00 of the next day in Berlin.
    assert_eq!(invalid.display_start_date_in(&berlin()), date(2026, 9, 10));
    assert_eq!(
        invalid.display_start_date_in(&TimeZone::UTC),
        date(2026, 9, 9)
    );
}

#[test]
fn invitation_status_and_availability_have_user_facing_labels() {
    for (status, label) in [
        (InvitationStatus::Accepted, "accepted"),
        (InvitationStatus::Declined, "declined"),
        (InvitationStatus::Tentative, "maybe"),
        (InvitationStatus::Pending, "pending"),
        (InvitationStatus::Delegated, "delegated"),
        (InvitationStatus::Unknown, "unknown"),
    ] {
        assert_eq!(status.to_string(), label);
    }
    for (availability, label) in [
        (Availability::Busy, "busy"),
        (Availability::Free, "free"),
        (Availability::Tentative, "tentative"),
        (Availability::Unavailable, "unavailable"),
        (Availability::NotSupported, "not supported"),
    ] {
        assert_eq!(availability.to_string(), label);
    }
}

#[test]
fn untitled_event_keeps_an_empty_title_and_shows_a_placeholder() {
    let day = date(2026, 7, 15);
    let mut event = zoned_event(&berlin(), (day, 9), (day, 10));
    String::new().clone_into(&mut event.title);
    assert_eq!(event.display_title(), "(Untitled)");
    let decoded: Event = serde_json::from_value(serde_json::to_value(&event).unwrap()).unwrap();
    assert_eq!(decoded.title, "");
    "Probe 🎻".clone_into(&mut event.title);
    assert_eq!(event.display_title(), "Probe 🎻");
}

#[test]
fn floating_event_drafts_send_no_zone_and_zoned_events_send_their_zone() {
    let day = date(2026, 7, 15);
    let mut event = zoned_event(&berlin(), (day, 9), (day, 10));
    "Europe/Berlin".clone_into(&mut event.time_zone);
    event.time_zone_provenance = TimeZoneProvenance::HelperFallback;
    assert_eq!(event.draft_time_zone(), "");
    event.time_zone_provenance = TimeZoneProvenance::ExplicitEvent;
    assert_eq!(event.draft_time_zone(), "Europe/Berlin");
    event.time_zone_provenance = TimeZoneProvenance::Unknown;
    assert_eq!(event.draft_time_zone(), "Europe/Berlin");
}

#[test]
fn search_text_is_lowercase_single_spaced_and_keeps_umlauts_and_emoji() {
    let mut event = zoned_event(&berlin(), (date(2026, 7, 15), 9), (date(2026, 7, 15), 10));
    "  ÜBUNG  🎻 Probe ".clone_into(&mut event.title);
    "Straße\n3".clone_into(&mut event.location);
    event.attendees = vec![Attendee {
        name: "Jörg".into(),
        email: "JOERG@example.org".into(),
        ..Attendee::default()
    }];
    let calendar: CalendarInfo = serde_json::from_value(serde_json::json!({
        "id": "calendar-1",
        "title": "Musik",
    }))
    .unwrap();
    assert_eq!(
        event.searchable_text(Some(&calendar)),
        "übung 🎻 probe straße 3 jörg joerg@example.org musik"
    );
    assert_eq!(
        event.searchable_text(None),
        "übung 🎻 probe straße 3 jörg joerg@example.org"
    );
}

#[test]
fn timed_event_occurs_on_each_local_day_that_it_touches() {
    let day = date(2026, 7, 15);
    let next = day + 1.day();
    let zone = berlin();
    let overnight = zoned_event(&zone, (day, 22), (next, 2));
    assert!(!overnight.occurs_on_in(&zone, day - 1.day()));
    assert!(overnight.occurs_on_in(&zone, day));
    assert!(overnight.occurs_on_in(&zone, next));
    assert!(!overnight.occurs_on_in(&zone, next + SignedDuration::from_hours(24)));
    assert!(!overnight.all_day_intersects_dates(day, next));
    assert_eq!(overnight.display_start_date_in(&zone), day);
}

#[test]
fn timed_event_that_ends_at_midnight_does_not_occur_on_the_next_day() {
    let day = date(2026, 7, 15);
    let next = day + 1.day();
    let zone = berlin();
    let evening = zoned_event(&zone, (day, 22), (next, 0));
    assert!(evening.occurs_on_in(&zone, day));
    assert!(!evening.occurs_on_in(&zone, next));
}

#[test]
fn zero_length_event_at_midnight_occurs_on_its_own_day() {
    let day = date(2026, 7, 15);
    let zone = berlin();
    let marker = zoned_event(&zone, (day, 0), (day, 0));
    assert!(!marker.occurs_on_in(&zone, day - 1.day()));
    assert!(marker.occurs_on_in(&zone, day));
    assert!(!marker.occurs_on_in(&zone, day + 1.day()));
}

#[test]
fn legacy_all_day_event_without_date_metadata_occurs_on_one_day() {
    let day = date(2026, 7, 15);
    let next = day + 1.day();
    let zone = berlin();
    let mut legacy = zoned_event(&zone, (day, 0), (next, 0));
    legacy.all_day = true;
    assert_eq!(legacy.all_day_date_range(), None);
    assert!(legacy.occurs_on_in(&zone, day));
    assert!(!legacy.occurs_on_in(&zone, next));
}

#[test]
fn the_zone_decides_the_local_dates_of_a_timed_event() {
    let day = date(2026, 7, 15);
    let berlin = berlin();
    // 00:00 CEST is 18:00 of the previous day in Santiago (UTC-4).
    let early = zoned_event(&berlin, (day, 0), (day, 1));
    let santiago = santiago();
    assert_eq!(early.display_start_date_in(&berlin), day);
    assert_eq!(early.display_start_date_in(&santiago), day - 1.day());
    assert!(early.occurs_on_in(&santiago, day - 1.day()));
    assert!(!early.occurs_on_in(&santiago, day));
}

#[test]
fn event_round_trips_with_camel_case_fields() {
    let attendee = Attendee {
        name: "Jürgen".into(),
        email: "juergen@example.com".into(),
        status: InvitationStatus::Tentative,
        is_current_user: true,
        role: "required".into(),
        participant_type: "person".into(),
        schedule_status: "delivered".into(),
    };
    let event = Event {
        id: "event-1".into(),
        provider_id: Some("provider-1".into()),
        series_id: Some("series-1".into()),
        calendar_id: "calendar-1".into(),
        title: "Planning".into(),
        start: utc(2026, 9, 10, 8, 0, 0),
        end: utc(2026, 9, 10, 9, 0, 0),
        all_day: false,
        all_day_start_date: None,
        all_day_end_date_exclusive: None,
        location: "Room 2".into(),
        notes: "Agenda".into(),
        url: "https://example.com".into(),
        time_zone: "Europe/Berlin".into(),
        time_zone_provenance: TimeZoneProvenance::ExplicitEvent,
        availability: Availability::NotSupported,
        organizer: None,
        attendees: vec![attendee],
        alarms: vec![],
        recurrence: vec![],
        has_recurrence: false,
        is_detached: true,
        invitation_status: InvitationStatus::Pending,
    };
    crate::model::assert_wire_round_trip(
        &event,
        serde_json::json!({
            "id": "event-1",
            "providerId": "provider-1",
            "seriesId": "series-1",
            "calendarId": "calendar-1",
            "title": "Planning",
            "start": "2026-09-10T08:00:00Z",
            "end": "2026-09-10T09:00:00Z",
            "allDay": false,
            "allDayStartDate": null,
            "allDayEndDateExclusive": null,
            "location": "Room 2",
            "notes": "Agenda",
            "url": "https://example.com",
            "timeZone": "Europe/Berlin",
            "timeZoneProvenance": "explicitEvent",
            "availability": "notSupported",
            "organizer": null,
            "attendees": [{
                "name": "Jürgen",
                "email": "juergen@example.com",
                "status": "tentative",
                "isCurrentUser": true,
                "role": "required",
                "participantType": "person",
                "scheduleStatus": "delivered",
            }],
            "alarms": [],
            "recurrence": [],
            "hasRecurrence": false,
            "isDetached": true,
            "invitationStatus": "pending",
        }),
    );
}

#[test]
fn the_location_lines_drop_blank_lines_and_the_spaces_around_each_line() {
    let mut event: Event =
        serde_json::from_value(all_day_event_json("2026-09-10", "2026-09-13")).unwrap();
    assert_eq!(event.location_lines().count(), 0);
    event.location = " Augustusplatz 1 \r\n\n  Leipzig\n".into();
    assert_eq!(
        event.location_lines().collect::<Vec<_>>(),
        ["Augustusplatz 1", "Leipzig"]
    );
}

#[test]
fn an_event_that_ends_at_a_gap_day_start_stays_on_its_day() {
    let zone = santiago();
    // Chile skips 2026-09-06 00:00: the day starts at 01:00 (UTC-3).
    let party = zoned_event(&zone, (date(2026, 9, 5), 20), (date(2026, 9, 6), 1));
    let saturday = date(2026, 9, 5);
    assert_eq!(party.date_span_in(&zone), (saturday, saturday));
    assert!(!party.occurs_on_in(&zone, date(2026, 9, 6)));
}

#[test]
fn touches_range_matches_all_day_events_by_date_and_other_events_by_instant() {
    let all_day: Event =
        serde_json::from_value(all_day_event_json("2026-09-10", "2026-09-12")).unwrap();
    // The instants of the all-day event lie outside this range, but its dates do not.
    let outside = (utc(2026, 1, 1, 0, 0, 0), utc(2026, 1, 2, 0, 0, 0));
    assert!(all_day.touches_range(outside, (date(2026, 9, 11), date(2026, 9, 12))));
    assert!(!all_day.touches_range(outside, (date(2026, 9, 12), date(2026, 9, 13))));

    let timed = zoned_event(&berlin(), (date(2026, 7, 15), 10), (date(2026, 7, 15), 11));
    let dates = (date(2026, 1, 1), date(2026, 1, 2));
    let around = (timed.start, timed.end);
    assert!(timed.touches_range(around, dates));
    assert!(!timed.touches_range(outside, (date(2026, 7, 15), date(2026, 7, 16))));
}
