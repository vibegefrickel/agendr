use super::*;

#[tokio::test]
async fn each_failed_calendar_change_shows_the_text_of_its_provider_error() {
    for (change, error, text) in calendar_failure_cases() {
        let case = format!("{change:?} {error:?}");
        // The details pane edits in place, so its form is the manager itself.
        let (form_modes, failed): (Vec<_>, fn(CalendarError) -> WorkerUpdate) = match change {
            CalendarChange::Create => (
                vec![Mode::CalendarManager, Mode::CalendarCreate],
                WorkerUpdate::CalendarCreateFailed,
            ),
            CalendarChange::Rename => (
                vec![Mode::CalendarDetails],
                WorkerUpdate::CalendarRenameFailed,
            ),
            CalendarChange::Color => (
                vec![Mode::CalendarDetails],
                WorkerUpdate::CalendarColorFailed,
            ),
            CalendarChange::Delete => (
                vec![Mode::CalendarManager, Mode::CalendarDeleteConfirm],
                WorkerUpdate::CalendarDeleteFailed,
            ),
        };
        let mut app = app_in_calendar_manager().await;
        assert!(
            submit_calendar_change(&mut app, change).is_some(),
            "{change:?}"
        );
        assert_eq!(modes(&app), form_modes, "{change:?}");
        if change != CalendarChange::Delete {
            app.apply_update(WorkerUpdate::CalendarSaving);
        }

        app.apply_update(failed(error));

        assert_eq!(
            status(&app),
            Some((text, crate::app::StatusKind::Error)),
            "{case}"
        );
        assert_eq!(app.mutation_state, MutationState::Failed, "{case}");
        // A failed form stays open for a retry. A failed delete closes its question.
        let expected = if change == CalendarChange::Delete {
            vec![Mode::CalendarManager]
        } else {
            form_modes
        };
        assert_eq!(modes(&app), expected, "{case}");
    }
}
