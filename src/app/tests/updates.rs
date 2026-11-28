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
