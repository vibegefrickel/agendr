use crate::{
    app::{App, DeleteFlow},
    model::EventSpan,
};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    text::{Line, Text},
    widgets::Paragraph,
};
use tuilibr::frame::dialog_box;

/// Draws the question that a changed form asks before it closes.
pub(in crate::ui) fn draw_discard_confirm(frame: &mut Frame<'_>, body: Rect) {
    let inner = dialog_box(
        frame,
        body,
        "Unsaved Changes",
        (48, 5),
        Some("Y save · N discard · Esc continue editing"),
    );
    frame.render_widget(Paragraph::new("Save changes before closing?"), inner);
}

/// Draws the choice between one occurrence and all future events.
pub(in crate::ui) fn draw_recurring_scope(frame: &mut Frame<'_>, title: &str, body: Rect) {
    let inner = dialog_box(frame, body, title, (52, 6), Some("Esc cancel"));
    frame.render_widget(
        Paragraph::new(vec![
            Line::from("1  This occurrence"),
            Line::from("2  This and future events"),
        ])
        .alignment(Alignment::Center),
        inner,
    );
}

/// Draws the delete confirmation with the title and the scope.
pub(in crate::ui) fn draw_delete(frame: &mut Frame<'_>, app: &App, flow: &DeleteFlow, body: Rect) {
    // The delete acts on the event of the flow, not on the current selection.
    let title = app
        .snapshot
        .events
        .iter()
        .find(|event| event.id == flow.event_id)
        .map_or("event", |event| event.display_title());
    let scope = match flow.span() {
        EventSpan::ThisEvent => "This occurrence",
        EventSpan::FutureEvents => "This and future events",
    };
    let text = Text::from(vec![
        Line::from(format!("Delete “{title}”?")),
        Line::from(""),
        Line::from(format!("Scope: {scope}")),
    ]);
    let inner = dialog_box(
        frame,
        body,
        "Confirm Delete",
        (58, 7),
        Some("Y / Enter confirm · N / Esc cancel"),
    );
    frame.render_widget(Paragraph::new(text).alignment(Alignment::Center), inner);
}

#[cfg(test)]
mod tests {
    use crate::{app::Zoom, ui::draw};
    use ratatui::{Terminal, backend::TestBackend};

    #[tokio::test]
    async fn the_delete_popup_names_the_event_of_the_flow() {
        let mut app = crate::ui::test_support::dense_day_app(2, false).await;
        app.zoom = Zoom::Days(1);
        app.enter_modal(crate::app::Modal::Delete(crate::app::DeleteFlow {
            event_id: "dense-1".into(),
            recurrence_scope: None,
        }));
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = crate::ui::test_support::rendered(&terminal);
        assert!(contents.contains("Delete “Dense event 1”?"), "{contents}");
        assert!(contents.contains("Scope: This occurrence"), "{contents}");
        assert!(contents.contains("╭─ Confirm Delete ─"), "{contents}");
        assert!(
            contents.contains(" Y / Enter confirm · N / Esc cancel ─╯"),
            "{contents}"
        );
    }

    #[tokio::test]
    async fn the_unsaved_changes_box_shows_the_question_and_the_answers_as_the_hint() {
        let mut app = crate::ui::test_support::dense_day_app(1, false).await;
        app.enter_modal(crate::app::Modal::DiscardConfirm);
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = crate::ui::test_support::rendered(&terminal);
        assert!(contents.contains("╭─ Unsaved Changes ─"), "{contents}");
        assert!(
            contents.contains("Save changes before closing?"),
            "{contents}"
        );
        assert!(
            contents.contains(" Y save · N discard · Esc continue editing ─╯"),
            "{contents}"
        );
    }

    #[tokio::test]
    async fn the_delete_popup_names_the_future_scope_of_a_series() {
        let mut app = crate::ui::test_support::dense_day_app(1, false).await;
        app.zoom = Zoom::Days(1);
        app.enter_modal(crate::app::Modal::Delete(crate::app::DeleteFlow {
            event_id: "dense-0".into(),
            recurrence_scope: Some(crate::model::RecurrenceMutationScope::FutureEvents),
        }));
        let mut terminal = Terminal::new(TestBackend::new(120, 40)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = crate::ui::test_support::rendered(&terminal);
        assert!(
            contents.contains("Scope: This and future events"),
            "{contents}"
        );
    }

    #[test]
    fn the_recurring_scope_box_shows_the_title_the_choices_and_the_hint() {
        let mut terminal = Terminal::new(TestBackend::new(80, 24)).unwrap();
        terminal
            .draw(|frame| {
                super::draw_recurring_scope(
                    frame,
                    "Edit recurring event",
                    ratatui::layout::Rect::new(0, 0, 80, 23),
                );
            })
            .unwrap();
        let contents = crate::ui::test_support::rendered(&terminal);
        assert!(contents.contains("╭─ Edit recurring event ─"), "{contents}");
        assert!(contents.contains("2  This and future events"), "{contents}");
        assert!(contents.contains(" Esc cancel ─╯"), "{contents}");
    }
}
