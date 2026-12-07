use super::*;

#[test]
fn a_status_update_of_the_worker_shows_as_a_notice() {
    let mut app = App::new(Config::default(), Snapshot::default());
    app.apply_update(WorkerUpdate::Status("Opened event link".into()));
    assert_eq!(
        app.visible_message(),
        Some(VisibleStatus::Notice("Opened event link"))
    );
}

#[test]
fn a_synced_update_marks_the_snapshot_as_refreshed_at_the_app_clock() {
    use crate::test_time::{berlin, zoned};
    use jiff::civil::date;
    let now = zoned(&berlin(), date(2026, 9, 10).at(10, 0, 0, 0));
    let mut app = App::with_clock(
        Config::default(),
        Snapshot::default(),
        Clock::Fixed(now.clone()),
    );
    app.snapshot.updated_at = Some(now.timestamp() - jiff::SignedDuration::from_hours(1));

    app.apply_update(WorkerUpdate::Synced);

    assert_eq!(app.snapshot.updated_at, Some(now.timestamp()));
}
