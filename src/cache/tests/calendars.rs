use super::*;

#[test]
fn keeps_user_calendar_visibility_during_metadata_refresh() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let mut calendar = CalendarInfo {
        id: "cal-1".into(),
        source_id: "source-1".into(),
        permissions: crate::model::CalendarPermissions::default(),
        title: "Work".into(),
        account: String::new(),
        provider: "Local".into(),
        color: "#fff".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    };
    cache.save_calendars(&[calendar.clone()]).unwrap();
    cache.set_calendar_enabled("cal-1", false).unwrap();
    calendar.title = "Renamed".into();
    cache.save_calendars(&[calendar]).unwrap();
    let snapshot = cache.load_snapshot().unwrap();
    assert!(!snapshot.calendars[0].enabled);
    assert_eq!(snapshot.calendars[0].title, "Renamed");
}

#[test]
fn metadata_refresh_prunes_deleted_calendar_visibility_and_events() {
    let dir = tempfile::tempdir().unwrap();
    let cache = Cache::open(dir.path().join("cache.db")).unwrap();
    let calendar = CalendarInfo {
        id: "cal-delete".into(),
        source_id: "source-1".into(),
        permissions: crate::model::CalendarPermissions::default(),
        title: "Delete Me".into(),
        account: String::new(),
        provider: "Local".into(),
        color: "#fff".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    };
    cache.save_calendars(&[calendar]).unwrap();
    cache.set_calendar_enabled("cal-delete", false).unwrap();
    let mut deleted_event = event("orphan");
    deleted_event.calendar_id = "cal-delete".into();
    cache
        .replace_events(
            "2026-01-01T00:00:00Z".parse().unwrap(),
            "2027-01-01T00:00:00Z".parse().unwrap(),
            &[deleted_event],
        )
        .unwrap();

    // A calendar list without the ID means that the calendar is gone. Its visibility and its
    // events go away too.
    let replacement = CalendarInfo {
        id: "cal-remaining".into(),
        source_id: "source-1".into(),
        permissions: crate::model::CalendarPermissions::default(),
        title: "Remaining".into(),
        account: String::new(),
        provider: "Local".into(),
        color: "#fff".into(),
        is_writable: true,
        enabled: true,
        is_default: false,
    };
    cache.save_calendars(&[replacement]).unwrap();
    let snapshot = cache.load_snapshot().unwrap();
    assert_eq!(snapshot.calendars.len(), 1);
    assert_eq!(snapshot.calendars[0].id, "cal-remaining");
    assert!(snapshot.events.is_empty());
}

#[test]
fn visibility_change_for_an_unknown_calendar_changes_nothing() {
    let (_dir, cache) = temporary_cache();
    cache.set_calendar_enabled("missing", false).unwrap();
    assert!(cache.load_snapshot().unwrap().calendars.is_empty());
}
