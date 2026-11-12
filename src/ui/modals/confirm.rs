use crate::ui::text::{centered_fixed, fit_into, popup_block};
use crate::ui::theme::palette;
use crate::{
    app::{App, DeleteFlow},
    model::EventSpan,
};
use ratatui::{
    Frame,
    layout::{Alignment, Rect},
    style::Style,
    text::{Line, Span, Text},
    widgets::{Clear, Paragraph},
};

/// Draws the question that a changed form asks before it closes.
pub(in crate::ui) fn draw_discard_confirm(frame: &mut Frame<'_>, body: Rect) {
    let area = fit_into(
        centered_fixed(
            frame.area(),
            46.min(frame.area().width),
            7.min(frame.area().height),
        ),
        body,
    );
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(vec![
            Line::from("Save changes before closing?"),
            Line::from(Span::styled(
                "Y save · N discard · Esc continue editing",
                Style::default().fg(palette().muted),
            )),
        ])
        .block(popup_block(" Unsaved Changes ")),
        area,
    );
}

/// Draws the choice between one occurrence and all future events.
pub(in crate::ui) fn draw_recurring_scope(frame: &mut Frame<'_>, title: &str, body: Rect) {
    let area = fit_into(centered_fixed(frame.area(), 52, 9), body);
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(vec![
            Line::from("1  This occurrence"),
            Line::from("2  This and future events"),
            Line::from(""),
            Line::from(Span::styled(
                "Esc  Cancel",
                Style::default().fg(palette().muted),
            )),
        ])
        .alignment(Alignment::Center)
        .block(popup_block(&format!(" {title} "))),
        area,
    );
}

/// Draws the delete confirmation with the title and the scope.
pub(in crate::ui) fn draw_delete(frame: &mut Frame<'_>, app: &App, flow: &DeleteFlow, body: Rect) {
    let area = fit_into(centered_fixed(frame.area(), 58, 9), body);
    frame.render_widget(Clear, area);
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
        Line::from(""),
        Line::from(Span::styled(
            "Y / Enter confirm · N / Esc cancel",
            Style::default().fg(palette().muted),
        )),
    ]);
    frame.render_widget(
        Paragraph::new(text)
            .alignment(Alignment::Center)
            .block(popup_block(" Confirm Delete ")),
        area,
    );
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
}
