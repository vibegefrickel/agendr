use super::text::{content_block, date_title, draw_empty, time_text};
use super::theme::{calendar_color, palette};
use crate::{
    app::{AgendaAnchor, App},
    layout::{AgendaRow, AgendaRows},
};
use chrono::Local;
use ratatui::{
    Frame,
    layout::Rect,
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{List, ListItem, ListState},
};

/// The agenda events are `trace` events: the rows contain event titles, and the counts come with
/// each frame.
pub(super) fn draw_agenda(frame: &mut Frame<'_>, app: &App, area: Rect) {
    let block = content_block(Line::from(Span::styled(
        format!(" {} ", date_title(app)),
        Style::default()
            .fg(palette().text)
            .add_modifier(Modifier::BOLD),
    )));
    let events = app.visible_events();
    if events.is_empty() {
        let inner = block.inner(area);
        frame.render_widget(block, area);
        draw_empty(
            frame,
            inner,
            "Nothing scheduled",
            "Press n to create an event",
        );
        return;
    }
    let today = app.clock.today();
    let agenda = AgendaRows::new(app, &events);
    let mut items = Vec::new();
    let mut grouped_rows = 0usize;
    for row in &agenda.rows {
        let (date, event_index) = match *row {
            AgendaRow::Date(date) => {
                let relative = match date.signed_duration_since(today).num_days() {
                    0 => "Today".to_owned(),
                    1 => "Tomorrow".to_owned(),
                    -1 => "Yesterday".to_owned(),
                    _ => date.format("%A, %-d %B").to_string(),
                };
                tracing::trace!(row = items.len(), %date, "agenda date header");
                items.push(ListItem::new(Line::from(Span::styled(
                    format!(" {relative}"),
                    Style::default()
                        .fg(palette().accent)
                        .add_modifier(Modifier::BOLD),
                ))));
                grouped_rows += 1;
                continue;
            }
            AgendaRow::Event { date, event_index } => (date, event_index),
        };
        let event = events[event_index];
        let calendar = app.calendar(&event.calendar_id);
        let row_index = items.len();
        tracing::trace!(
            row = row_index,
            %date,
            event_index,
            event_id = ?event.id,
            title = ?event.title,
            selected = event_index == app.selected_event,
            "agenda event row"
        );
        items.push(ListItem::new(Line::from(vec![
            Span::styled(
                if event.all_day {
                    "  All day  ".to_owned()
                } else if event.display_start_date() < date {
                    "  ↳ cont.  ".to_owned()
                } else {
                    format!(
                        "  {:<9}",
                        time_text(app, &event.start.with_timezone(&Local))
                    )
                },
                Style::default().fg(palette().muted),
            ),
            Span::styled(
                "● ",
                Style::default().fg(calendar_color(calendar.map(|c| c.color.as_str()))),
            ),
            Span::styled(
                event.title.clone(),
                Style::default()
                    .fg(palette().text)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!("  {}", calendar.map_or("Unknown", |c| c.title.as_str())),
                Style::default().fg(palette().muted),
            ),
        ])));
    }
    tracing::trace!(
        input_events = events.len(),
        grouped_rows,
        rendered_rows = items.len(),
        viewport_rows = block.inner(area).height,
        "agenda render"
    );
    let viewport_rows = block.inner(area).height;
    let total_rows = items.len();
    let list = List::new(items)
        .block(block)
        .highlight_style(Style::default().bg(palette().highlight))
        .highlight_symbol("▶");
    let selected_list_index = agenda.first_row_of(app.selected_event).filter(|row| {
        app.agenda_anchor != AgendaAnchor::Today || *row < usize::from(viewport_rows)
    });
    let mut state = ListState::default().with_selected(selected_list_index);
    tracing::trace!(
        selected_event = app.selected_event,
        ?selected_list_index,
        offset_before = state.offset(),
        total_rows,
        viewport_rows,
        "agenda state"
    );
    frame.render_stateful_widget(list, area, &mut state);
    tracing::trace!(offset_after = state.offset(), "agenda state");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        app::View,
        layout::agenda_event_rows,
        ui::{
            draw, sync_timeline_viewport,
            test_support::{
                agenda_frame_log, august_27_mixed_event_app, dense_day_app, fixture_local_utc,
                rendered,
            },
        },
    };
    use chrono::{Duration, NaiveDate};
    use ratatui::{Terminal, backend::TestBackend};

    #[tokio::test]
    async fn agenda_today_reanchors_the_rendered_list_and_retains_only_visible_focus() {
        let today = NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        let mut app = dense_day_app(30, false).await;
        for (index, event) in app.snapshot.events.iter_mut().enumerate() {
            event.start = fixture_local_utc("2026-10-01 09:00")
                + Duration::days(i64::try_from(index).unwrap());
            event.end = event.start + Duration::hours(1);
            event.title = format!("October appointment {index}");
        }
        // A continuation belongs to Today's first section without changing ID.
        app.snapshot.events[0].start -= Duration::days(2);
        app.view = View::Agenda;
        let area = Rect::new(0, 0, 120, 20);
        for initial in [today - Duration::days(30), today + Duration::days(19)] {
            app.active_date = initial;
            app.selected_event = app
                .visible_events()
                .iter()
                .position(|e| e.id == "dense-20")
                .unwrap();
            let mut terminal = Terminal::new(TestBackend::new(120, 20)).unwrap();
            terminal
                .draw(|frame| draw_agenda(frame, &app, area))
                .unwrap();
            assert!(!rendered(&terminal).contains("October appointment 0"));
            app.go_to_today_at(today);
            sync_timeline_viewport(&mut app, area);
            assert_eq!(app.active_date, today);
            assert!(app.selected_event_ref().is_none());
            terminal
                .draw(|frame| draw_agenda(frame, &app, area))
                .unwrap();
            let text = rendered(&terminal);
            assert!(text.contains("Agenda from October 1, 2026"), "{text}");
            assert!(text.contains("October appointment 0"), "{text}");
            assert!(text.contains("↳ cont."), "{text}");
        }
        app.selected_event = 0;
        app.go_to_today_at(today);
        sync_timeline_viewport(&mut app, area);
        assert_eq!(app.selected_event_ref().unwrap().id, "dense-0");

        // Even a Today occurrence must not scroll away from the first section.
        for event in &mut app.snapshot.events {
            event.start = fixture_local_utc("2026-10-01 09:00");
            event.end = event.start + Duration::hours(1);
        }
        app.selected_event = 29;
        app.go_to_today_at(today);
        sync_timeline_viewport(&mut app, area);
        assert!(app.selected_event_ref().is_none());
    }

    #[tokio::test]
    async fn agenda_daily_rows_preserve_spans_and_simultaneous_occurrences_through_cache() {
        let mut app = dense_day_app(1, false).await;
        let template = app.snapshot.events[0].clone();
        let anchor = NaiveDate::from_ymd_opt(2026, 9, 28).unwrap();
        let tomorrow = anchor.succ_opt().unwrap();
        let specifications = [
            (
                "span",
                "Dmitriy Homeoffice",
                "2026-09-28 08:07",
                "2026-09-29 18:07",
            ),
            (
                "sven",
                "Sven Homeoffice",
                "2026-09-29 08:00",
                "2026-09-29 17:00",
            ),
            (
                "rec-mon",
                "Recurring homeoffice",
                "2026-09-28 08:00",
                "2026-09-28 17:00",
            ),
            (
                "rec-tue",
                "Recurring homeoffice",
                "2026-09-29 08:00",
                "2026-09-29 17:00",
            ),
            (
                "standup",
                "Dev Stand-up",
                "2026-09-29 09:45",
                "2026-09-29 10:00",
            ),
            (
                "weekly",
                "Weekly Update",
                "2026-09-29 10:30",
                "2026-09-29 11:00",
            ),
            (
                "biweekly",
                "2 weekly Meeting",
                "2026-09-29 11:45",
                "2026-09-29 12:15",
            ),
            (
                "lesson",
                "Veronica Lesson",
                "2026-09-29 16:15",
                "2026-09-29 18:30",
            ),
            (
                "dance",
                "Veronica Dance",
                "2026-09-29 18:00",
                "2026-09-29 19:00",
            ),
        ];
        app.snapshot.events = specifications
            .iter()
            .map(|(id, title, start, end)| {
                let mut event = template.clone();
                event.id = (*id).into();
                event.title = (*title).into();
                event.start = fixture_local_utc(start);
                event.end = fixture_local_utc(end);
                event.has_recurrence = id.starts_with("rec-") || *id == "sven";
                event
            })
            .collect();
        app.view = View::Agenda;
        app.active_date = anchor;
        let directory = tempfile::tempdir().unwrap();
        let cache = crate::cache::Cache::open(directory.path().join("agenda.sqlite3")).unwrap();
        cache.save_calendars(&app.snapshot.calendars).unwrap();
        let (start, end) = app.view_range();
        cache
            .replace_events(start, end, &app.snapshot.events)
            .unwrap();
        assert_eq!(
            cache.load_snapshot().unwrap().events.len(),
            specifications.len()
        );
        for selected_id in ["span", "sven", "rec-tue"] {
            app.selected_event = app
                .visible_events()
                .iter()
                .position(|event| event.id == selected_id)
                .unwrap();
            let mut snapshot = cache.load_snapshot().unwrap();
            snapshot.events.reverse();
            app.apply_update(crate::app::WorkerUpdate::Snapshot(snapshot));
            assert_eq!(app.selected_event_ref().unwrap().id, selected_id);
        }
        let visible = app.visible_events();
        let rows = agenda_event_rows(&visible, anchor, tomorrow.succ_opt().unwrap());
        let tuesday_ids = rows
            .iter()
            .filter(|(date, _)| *date == tomorrow)
            .map(|(_, index)| visible[*index].id.as_str())
            .collect::<Vec<_>>();
        assert_eq!(tuesday_ids.len(), 8);
        for id in [
            "span", "sven", "rec-tue", "standup", "weekly", "biweekly", "lesson", "dance",
        ] {
            assert!(tuesday_ids.contains(&id), "missing {id}");
        }
        assert!(
            rows.iter()
                .any(|(date, index)| *date == anchor && visible[*index].id == "rec-mon")
        );
        app.selected_event = usize::MAX;
        let mut terminal = Terminal::new(TestBackend::new(140, 35)).unwrap();
        terminal
            .draw(|frame| draw_agenda(frame, &app, frame.area()))
            .unwrap();
        let output = rendered(&terminal);
        assert_eq!(output.matches("Dmitriy Homeoffice").count(), 2);
        assert!(output.contains("Sven Homeoffice"));
        assert!(output.contains("↳ cont."));
    }

    #[tokio::test]
    async fn agenda_keeps_every_visible_event_and_places_spans_on_its_first_day() {
        let mut app = august_27_mixed_event_app().await;
        app.view = View::Agenda;

        let visible = app.visible_events();
        assert_eq!(visible.len(), 8);
        let titles = visible
            .iter()
            .map(|event| event.title.clone())
            .collect::<Vec<_>>();

        let mut terminal = Terminal::new(TestBackend::new(120, 60)).unwrap();
        terminal.draw(|frame| draw(frame, &app)).unwrap();
        let contents = rendered(&terminal);
        for title in &titles {
            assert!(
                contents.contains(title),
                "missing {title:?} in {contents:?}"
            );
        }
        assert!(contents.contains("Thursday, 27 August"), "{contents:?}");
        assert!(!contents.contains("Monday, 17 August"), "{contents:?}");

        app.selected_event = titles.len() - 1;
        let selected_title = titles.last().unwrap();
        let mut short_terminal = Terminal::new(TestBackend::new(120, 8)).unwrap();
        short_terminal.draw(|frame| draw(frame, &app)).unwrap();
        assert!(
            rendered(&short_terminal).contains(selected_title),
            "the existing stateful agenda list must scroll to the selected event"
        );
    }

    #[tokio::test]
    async fn an_agenda_frame_logs_nothing_at_debug_and_its_rows_at_trace() {
        let log = agenda_frame_log("debug").await;
        assert_eq!(log, "");
        let log = agenda_frame_log("trace").await;
        for line in ["agenda render", "agenda state", "agenda event row"] {
            assert!(log.contains(line), "{line}: {log}");
        }
    }
}
