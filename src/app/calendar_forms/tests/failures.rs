use super::*;

#[tokio::test]
async fn each_failed_calendar_change_shows_the_text_of_its_provider_error() {
    for (change, error, text) in calendar_failure_cases() {
        let case = format!("{change:?} {error:?}");
        let (form_mode, failed): (_, fn(CalendarError) -> WorkerUpdate) = match change {
            CalendarChange::Create => (Mode::CalendarCreate, WorkerUpdate::CalendarCreateFailed),
            CalendarChange::Rename => (Mode::CalendarRename, WorkerUpdate::CalendarRenameFailed),
            CalendarChange::Color => (Mode::CalendarColor, WorkerUpdate::CalendarColorFailed),
            CalendarChange::Delete => (
                Mode::CalendarDeleteConfirm,
                WorkerUpdate::CalendarDeleteFailed,
            ),
        };
        let mut app = app_in_calendar_manager().await;
        assert!(
            submit_calendar_change(&mut app, change).is_some(),
            "{change:?}"
        );
        assert_eq!(
            modes(&app),
            [Mode::CalendarManager, form_mode],
            "{change:?}"
        );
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
            vec![Mode::CalendarManager, form_mode]
        };
        assert_eq!(modes(&app), expected, "{case}");
    }
}
