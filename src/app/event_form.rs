//! The event editor, its fields and the delete and recurring-scope confirmations.

use crate::{
    app::{
        App, AppCommand, Clock, ClockZone, Modal, Mode,
        alarm_editor::AlarmEditorState,
        drag::EventMoveTarget,
        history::MutationState,
        recurrence_editor::{RecurrenceEditorState, RecurrenceEndMode, WeekdayCursor},
        worker::EventMutation,
    },
    model::{
        AlarmMutation, Availability, CalendarInfo, Event, EventDraft, EventSpan, EventTimeInput,
        EventTimeMutation, RecurrenceFrequency, RecurrenceMutationScope, RecurrenceRule,
        TimeZoneProvenance,
    },
};
use chrono::{DateTime, Datelike, Duration, NaiveDate, NaiveDateTime, NaiveTime, TimeZone, Utc};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::BTreeSet;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RecurrenceMutationAction {
    Edit,
    Delete,
    Move(EventMoveTarget),
}

/// The change of a recurring event that waits for its scope: this occurrence or the future ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecurringMutation {
    pub event_id: String,
    pub action: RecurrenceMutationAction,
}

impl RecurringMutation {
    /// Gives the mode of the scope question: a delete asks another title than an edit or a move.
    pub(super) fn mode(&self) -> Mode {
        match self.action {
            RecurrenceMutationAction::Delete => Mode::RecurringDeleteScope,
            RecurrenceMutationAction::Edit | RecurrenceMutationAction::Move(_) => {
                Mode::RecurringEditScope
            }
        }
    }
}

/// The delete confirmation of one event. The stable ID keeps the target when a refresh changes
/// the selected row while the confirmation is open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeleteFlow {
    pub event_id: String,
    /// Set only for a recurring event, after the scope question.
    pub recurrence_scope: Option<RecurrenceMutationScope>,
}

impl DeleteFlow {
    /// Gives the span of the delete. Only a recurring delete can cover the future events.
    pub fn span(&self) -> EventSpan {
        match self.recurrence_scope {
            Some(RecurrenceMutationScope::FutureEvents) => EventSpan::FutureEvents,
            Some(RecurrenceMutationScope::ThisEvent) | None => EventSpan::ThisEvent,
        }
    }
}

/// Gives the mutation scope that matches the chosen span of a recurring event.
fn recurrence_scope_for(span: EventSpan) -> RecurrenceMutationScope {
    match span {
        EventSpan::ThisEvent => RecurrenceMutationScope::ThisEvent,
        EventSpan::FutureEvents => RecurrenceMutationScope::FutureEvents,
    }
}

impl App {
    pub(super) fn handle_form(&mut self, key: KeyEvent) -> Option<AppCommand> {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('s') {
            return self.save_form();
        }
        let Some(Modal::Form(form)) = self.modal_stack.last_mut() else {
            return None;
        };
        let alarms_locked = form.field() == FormField::Alarms
            && form.all_day
            && !form.alarm_state.allows_all_day_actions();
        // The navigation keys and Esc must leave a locked field.
        let navigates = matches!(
            key.code,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down | KeyCode::Esc
        );
        if alarms_locked && !navigates {
            self.set_error("Reminders are unavailable for all-day events");
            return None;
        }
        if form.field() == FormField::Alarms
            && !alarms_locked
            && let Some(result) = form.alarm_state.handle_key(key, &form.time_zone)
        {
            match result {
                Ok(changed) => form.dirty |= changed,
                Err(error) => self.set_error(error),
            }
            return None;
        }
        match key.code {
            KeyCode::Esc => {
                if form.dirty {
                    self.enter_modal(Modal::DiscardConfirm);
                } else {
                    self.finish_editor_cancel();
                }
            }
            KeyCode::Tab | KeyCode::Down => form.next_field(),
            KeyCode::BackTab | KeyCode::Up => form.previous_field(),
            KeyCode::Left => {
                let changes_value = form.is_toggle();
                form.adjust(-1, &self.snapshot.calendars, self.clock);
                form.dirty |= changes_value;
            }
            KeyCode::Right => {
                let changes_value = form.is_toggle();
                form.adjust(1, &self.snapshot.calendars, self.clock);
                form.dirty |= changes_value;
            }
            KeyCode::Char(' ') if form.field() == FormField::Weekdays => {
                form.toggle_weekday();
                form.dirty = true;
            }
            KeyCode::Char(' ') if form.is_toggle() => {
                form.adjust(1, &self.snapshot.calendars, self.clock);
                form.dirty = true;
            }
            KeyCode::Backspace => {
                form.dirty |= form.backspace(self.clock);
            }
            KeyCode::Char(character) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                form.dirty |= form.push(character, self.clock);
            }
            _ => {}
        }
        None
    }

    /// Keeps `handle_form` short; Ctrl-S turns the form into a create or an update.
    fn save_form(&mut self) -> Option<AppCommand> {
        if self.mutation_state == MutationState::Saving {
            return None;
        }
        let form = self.event_form()?;
        let (draft, span, alarm_mutation) =
            match form.to_draft(&self.snapshot.calendars, self.clock) {
                Ok(parts) => parts,
                Err(error) => {
                    self.set_error(error);
                    return None;
                }
            };
        let time_mutation = match form.time_mutation() {
            Ok(mutation) => mutation,
            Err(error) => {
                self.set_error(error);
                return None;
            }
        };
        let recurrence_scope = form.recurrence_scope;
        self.mutation_state = MutationState::Saving;
        let mutation = if draft.id.is_some() {
            EventMutation::Update {
                event: draft,
                span,
                recurrence_scope,
                alarms: alarm_mutation,
                time_mutation,
            }
        } else {
            EventMutation::Create { event: draft }
        };
        Some(mutation.into())
    }

    pub(super) fn handle_discard_confirm(&mut self, key: KeyEvent) -> Option<AppCommand> {
        match key.code {
            KeyCode::Char('y' | 'Y') => {
                self.leave_modal();
                return self.handle_form(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL));
            }
            KeyCode::Char('n' | 'N') => {
                self.leave_modal();
                self.finish_editor_cancel();
            }
            KeyCode::Esc => self.leave_modal(),
            _ => {}
        }
        None
    }

    pub(super) fn handle_delete(&mut self, key: KeyEvent) -> Option<AppCommand> {
        match key.code {
            KeyCode::Esc | KeyCode::Char('q' | 'n' | 'N') => {
                self.leave_modal();
                if self.mode() != Mode::Details {
                    self.finish_interaction_return();
                }
            }
            KeyCode::Enter | KeyCode::Char('y') => {
                let Some(Modal::Delete(flow)) = self.modal().cloned() else {
                    return None;
                };
                self.close_all_modals();
                if self
                    .visible_events()
                    .iter()
                    .any(|event| event.id == flow.event_id)
                {
                    return Some(
                        EventMutation::Delete {
                            span: flow.span(),
                            event_id: flow.event_id,
                            recurrence_scope: flow.recurrence_scope,
                        }
                        .into(),
                    );
                }
                self.set_error("Event no longer exists");
            }
            _ => {}
        }
        None
    }

    /// Opens a new event editor with a clean state, so that every editor origin starts the same.
    fn open_event_form(&mut self, form: EventForm) {
        self.mutation_state = MutationState::Idle;
        self.enter_modal(Modal::Form(Box::new(form)));
    }

    pub(super) fn begin_new_form(&mut self) {
        let writable = self
            .snapshot
            .calendars
            .iter()
            .position(|calendar| calendar.is_writable);
        match writable {
            Some(index) => {
                let form = EventForm::new(
                    index,
                    &self.snapshot.calendars,
                    self.active_date,
                    self.suggested_start_minute(),
                    self.config.event.default_duration_minutes,
                    self.clock,
                );
                self.open_event_form(form);
            }
            None => {
                self.set_error("No writable calendars are available");
            }
        }
    }

    pub(super) fn begin_edit_event(&mut self, event: Event) {
        if !self
            .calendar(&event.calendar_id)
            .is_some_and(|c| c.is_writable)
        {
            self.set_error("This calendar is read-only");
            return;
        }
        if event.has_recurrence {
            self.ensure_interaction_context(&event);
            self.enter_modal(Modal::RecurringScope(RecurringMutation {
                event_id: event.id,
                action: RecurrenceMutationAction::Edit,
            }));
            return;
        }
        self.ensure_interaction_context(&event);
        let form = EventForm::from_event(&event, &self.snapshot.calendars, self.clock);
        self.open_event_form(form);
    }

    pub(super) fn begin_duplicate_event(&mut self, event: &Event) {
        if !self
            .calendar(&event.calendar_id)
            .is_some_and(|calendar| calendar.is_writable)
        {
            self.set_error("This calendar is read-only");
            return;
        }
        if AlarmEditorState::from_existing(&event.alarms).is_protected() {
            self.set_error("This event has custom/protected alarms and cannot be duplicated");
            return;
        }
        self.ensure_interaction_context(event);
        let form = EventForm::duplicate_from(event, &self.snapshot.calendars, self.clock);
        self.open_event_form(form);
    }

    pub(super) fn begin_delete_event(&mut self, event: Event) {
        if !self
            .calendar(&event.calendar_id)
            .is_some_and(|c| c.is_writable)
        {
            self.set_error("This calendar is read-only");
            return;
        }
        self.ensure_interaction_context(&event);
        if event.has_recurrence {
            self.enter_modal(Modal::RecurringScope(RecurringMutation {
                event_id: event.id,
                action: RecurrenceMutationAction::Delete,
            }));
            return;
        }
        self.enter_modal(Modal::Delete(DeleteFlow {
            event_id: event.id,
            recurrence_scope: None,
        }));
    }

    pub(super) fn handle_recurring_scope(&mut self, key: KeyEvent) -> Option<AppCommand> {
        if matches!(key.code, KeyCode::Esc | KeyCode::Char('q')) {
            self.leave_modal();
            if self.mode() != Mode::Details {
                self.finish_interaction_return();
            }
            return None;
        }
        let span = match key.code {
            KeyCode::Char('1') => EventSpan::ThisEvent,
            KeyCode::Char('2') => EventSpan::FutureEvents,
            _ => return None,
        };
        let Some(Modal::RecurringScope(RecurringMutation { event_id, action })) =
            self.modal().cloned()
        else {
            return None;
        };
        let Some(event) = self
            .visible_events()
            .into_iter()
            .find(|event| event.id == event_id)
            .cloned()
        else {
            self.set_error("Event no longer exists");
            self.leave_modal();
            return None;
        };
        let recurrence_scope = recurrence_scope_for(span);
        match action {
            RecurrenceMutationAction::Edit => {
                let mut form = EventForm::from_event(&event, &self.snapshot.calendars, self.clock);
                form.span = span;
                form.recurrence_scope = Some(recurrence_scope);
                self.replace_modal(Modal::Form(Box::new(form)));
            }
            RecurrenceMutationAction::Delete => {
                self.replace_modal(Modal::Delete(DeleteFlow {
                    event_id: event.id,
                    recurrence_scope: Some(recurrence_scope),
                }));
            }
            RecurrenceMutationAction::Move(target) => {
                self.leave_modal();
                return self.begin_move_event(event, target, Some(recurrence_scope));
            }
        }
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormField {
    Title,
    Calendar,
    Start,
    End,
    AllDay,
    Location,
    Notes,
    Url,
    Alarms,
    Recurrence,
    RecurrenceInterval,
    Weekdays,
    RecurrenceEnds,
    RecurrenceEndDate,
    RecurrenceOccurrences,
    TimeZone,
    Availability,
    Scope,
}

impl FormField {
    pub const ALL: [Self; 17] = [
        Self::Title,
        Self::Calendar,
        Self::Start,
        Self::End,
        Self::AllDay,
        Self::Location,
        Self::Notes,
        Self::Url,
        Self::Alarms,
        Self::Recurrence,
        Self::RecurrenceInterval,
        Self::Weekdays,
        Self::RecurrenceEnds,
        Self::RecurrenceEndDate,
        Self::RecurrenceOccurrences,
        Self::TimeZone,
        Self::Availability,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Title => "Title",
            Self::Calendar => "Calendar",
            Self::Start => "Start",
            Self::End => "End",
            Self::AllDay => "All day",
            Self::Location => "Location",
            Self::Notes => "Notes",
            Self::Url => "URL",
            Self::Alarms => "Alerts",
            Self::Recurrence => "Repeat",
            Self::RecurrenceInterval => "Interval",
            Self::Weekdays => "Days",
            Self::RecurrenceEnds => "Ends",
            Self::RecurrenceEndDate => "End date",
            Self::RecurrenceOccurrences => "Occurrences",
            Self::TimeZone => "Time zone",
            Self::Availability => "Availability",
            Self::Scope => "Edit scope",
        }
    }
}

/// One editor serves every mutation flow. Keeping its origin explicit avoids
/// treating a duplicate as an ordinary create merely because it has no ID yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditorMode {
    Create,
    Edit { event_id: String },
    Duplicate { source_id: String },
}

/// Whether a save accepts a blank title. An untitled event from Calendar.app can stay untitled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlankTitle {
    Required,
    Allowed,
}

#[derive(Debug, Clone)]
pub struct EventForm {
    pub editor_mode: EditorMode,
    pub id: Option<String>,
    pub(super) occurrence_id: Option<String>,
    pub(super) occurrence_start: Option<DateTime<Utc>>,
    pub(super) occurrence_calendar_id: Option<String>,
    pub title: String,
    pub calendar_index: usize,
    pub start: String,
    pub end: String,
    pub all_day: bool,
    pub location: String,
    pub notes: String,
    pub url: String,
    pub alarm_state: AlarmEditorState,
    pub recurrence: RecurrenceEditorState,
    pub weekday_cursor: WeekdayCursor,
    pub weekday_selection: BTreeSet<WeekdayCursor>,
    pub time_zone: String,
    pub time_zone_provenance: TimeZoneProvenance,
    pub availability: Availability,
    pub span: EventSpan,
    /// Set only by the recurring-mutation scope dialog. It is intentionally
    /// independent of the edited recurrence rule, which may itself change.
    pub recurrence_scope: Option<RecurrenceMutationScope>,
    pub selected: usize,
    pub(super) all_day_editor: Option<AllDayEditorState>,
    /// Timed buffers are retained only while a timed form is toggled into
    /// all-day mode, so toggling back restores exact timed input without
    /// treating those instants as all-day date identity.
    pub(super) all_day_timed_backup: Option<(String, String)>,
    /// The user changed a value since the form opened. Esc then asks before it discards.
    pub dirty: bool,
    /// The all-day value differs from the opened event. The save then replaces the time.
    pub(super) all_day_switched: bool,
    /// The alarm state that the last switch to all-day replaced. A switch back restores it.
    pub(super) all_day_alarm_backup: Option<AlarmEditorState>,
    /// An edit of an untitled event can keep it untitled.
    pub(super) blank_title: BlankTitle,
    /// The zone that the helper reported for a floating event. If the zone field still holds
    /// it, the save sends no zone, so the event stays floating.
    pub(super) fallback_time_zone: Option<String>,
}

#[derive(Debug, Clone)]
pub(super) struct AllDayEditorState {
    original_start: NaiveDate,
    original_end_exclusive: NaiveDate,
}

impl EventForm {
    pub fn new(
        calendar_index: usize,
        calendars: &[CalendarInfo],
        date: NaiveDate,
        start_minute: u16,
        duration_minutes: u16,
        clock: Clock,
    ) -> Self {
        let zone = clock.zone();
        let draft = EventDraft::new_in(
            &zone,
            clock.zoned_now().with_timezone(&Utc),
            calendars[calendar_index].id.clone(),
            date,
        );
        let start_local = date
            .and_hms_opt(
                u32::from((start_minute / 60).min(23)),
                (start_minute % 60).into(),
                0,
            )
            .and_then(|value| value.and_local_timezone(zone).single())
            .or_else(|| {
                draft
                    .time
                    .as_timed_range()
                    .map(|(start, _)| start.with_timezone(&zone))
            })
            // `EventDraft::new_in` always builds a timed draft; `now` only satisfies the type.
            .unwrap_or_else(|| clock.zoned_now());
        let end_local = start_local + Duration::minutes(i64::from(duration_minutes.max(1)));
        Self {
            editor_mode: EditorMode::Create,
            id: None,
            occurrence_id: None,
            occurrence_start: None,
            occurrence_calendar_id: None,
            title: String::new(),
            calendar_index,
            start: start_local.format("%Y-%m-%d %H:%M").to_string(),
            end: end_local.format("%Y-%m-%d %H:%M").to_string(),
            all_day: false,
            location: String::new(),
            notes: String::new(),
            url: String::new(),
            alarm_state: AlarmEditorState::new_event(),
            recurrence: RecurrenceEditorState::none(),
            weekday_cursor: WeekdayCursor::Monday,
            weekday_selection: BTreeSet::new(),
            time_zone: draft.time_zone,
            time_zone_provenance: TimeZoneProvenance::ExplicitEvent,
            availability: Availability::Busy,
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            selected: 0,
            all_day_editor: None,
            all_day_timed_backup: None,
            dirty: false,
            all_day_switched: false,
            all_day_alarm_backup: None,
            blank_title: BlankTitle::Required,
            fallback_time_zone: None,
        }
    }

    pub fn from_event(event: &Event, calendars: &[CalendarInfo], clock: Clock) -> Self {
        let zone = clock.zone();
        let trusted_all_day = event.all_day_date_range();
        let weekday_selection: BTreeSet<WeekdayCursor> = event
            .recurrence
            .first()
            .filter(|rule| rule.frequency == RecurrenceFrequency::Weekly)
            .map(|rule| {
                rule.days_of_week
                    .iter()
                    .filter_map(|day| WeekdayCursor::from_code(day))
                    .collect()
            })
            .unwrap_or_default();
        let weekday_cursor = weekday_selection
            .iter()
            .next()
            .copied()
            .unwrap_or(WeekdayCursor::Monday);
        Self {
            editor_mode: EditorMode::Edit {
                event_id: event.id.clone(),
            },
            id: event.provider_id.clone(),
            occurrence_id: Some(event.id.clone()),
            occurrence_start: Some(event.start),
            occurrence_calendar_id: Some(event.calendar_id.clone()),
            title: event.title.clone(),
            calendar_index: calendars
                .iter()
                .position(|c| c.id == event.calendar_id)
                .unwrap_or(0),
            start: trusted_all_day.map_or_else(
                || {
                    event
                        .start
                        .with_timezone(&zone)
                        .format("%Y-%m-%d %H:%M")
                        .to_string()
                },
                |(start, _)| start.to_string(),
            ),
            end: trusted_all_day
                .and_then(|(_, end)| end.checked_sub_signed(Duration::days(1)))
                .map_or_else(
                    || {
                        event
                            .end
                            .with_timezone(&zone)
                            .format("%Y-%m-%d %H:%M")
                            .to_string()
                    },
                    |end| end.to_string(),
                ),
            all_day: event.all_day,
            location: event.location.clone(),
            notes: event.notes.clone(),
            url: event.url.clone(),
            alarm_state: AlarmEditorState::from_event_alarms(
                &event.alarms,
                event.all_day,
                event.time_zone_provenance,
            ),
            recurrence: RecurrenceEditorState::from_rules_in(
                &event.recurrence,
                event_zone(&event.time_zone, clock),
            ),
            weekday_cursor,
            weekday_selection,
            time_zone: event.time_zone.clone(),
            time_zone_provenance: event.time_zone_provenance,
            availability: event.availability,
            span: EventSpan::ThisEvent,
            recurrence_scope: None,
            selected: 0,
            all_day_editor: trusted_all_day.map(|(original_start, original_end_exclusive)| {
                AllDayEditorState {
                    original_start,
                    original_end_exclusive,
                }
            }),
            all_day_timed_backup: None,
            dirty: false,
            all_day_switched: false,
            all_day_alarm_backup: None,
            blank_title: if event.title.trim().is_empty() {
                BlankTitle::Allowed
            } else {
                BlankTitle::Required
            },
            fallback_time_zone: (event.time_zone_provenance == TimeZoneProvenance::HelperFallback)
                .then(|| event.time_zone.clone()),
        }
    }

    pub fn duplicate_from(event: &Event, calendars: &[CalendarInfo], clock: Clock) -> Self {
        let mut form = Self::from_event(event, calendars, clock);
        form.editor_mode = EditorMode::Duplicate {
            source_id: event.id.clone(),
        };
        form.id = None;
        form.occurrence_id = None;
        form.occurrence_start = None;
        form.occurrence_calendar_id = None;
        form.recurrence = RecurrenceEditorState::none();
        form.weekday_selection.clear();
        form.span = EventSpan::ThisEvent;
        form.blank_title = BlankTitle::Required;
        form.fallback_time_zone = None;
        form
    }

    pub fn field(&self) -> FormField {
        self.visible_fields()
            .get(self.selected)
            .copied()
            .unwrap_or(FormField::Title)
    }
    pub fn visible_fields(&self) -> Vec<FormField> {
        let mut fields = FormField::ALL.to_vec();
        let is_structured = matches!(self.recurrence, RecurrenceEditorState::Structured(_));
        if !is_structured {
            fields.retain(|field| *field != FormField::RecurrenceInterval);
        }
        let weekly = matches!(&self.recurrence, RecurrenceEditorState::Structured(data) if data.rule.frequency == RecurrenceFrequency::Weekly);
        if !weekly {
            fields.retain(|field| *field != FormField::Weekdays);
        }
        match &self.recurrence {
            RecurrenceEditorState::Structured(data) => match data.end_mode {
                RecurrenceEndMode::Never | RecurrenceEndMode::InvalidExisting => {
                    fields.retain(|field| {
                        !matches!(
                            field,
                            FormField::RecurrenceEndDate | FormField::RecurrenceOccurrences
                        )
                    });
                }
                RecurrenceEndMode::OnDate => {
                    fields.retain(|field| *field != FormField::RecurrenceOccurrences);
                }
                RecurrenceEndMode::AfterOccurrences => {
                    fields.retain(|field| *field != FormField::RecurrenceEndDate);
                }
            },
            RecurrenceEditorState::None | RecurrenceEditorState::Unsupported { .. } => {
                fields.retain(|field| {
                    !matches!(
                        field,
                        FormField::RecurrenceEnds
                            | FormField::RecurrenceEndDate
                            | FormField::RecurrenceOccurrences
                    )
                });
            }
        }
        fields
    }
    pub(super) fn normalize_cursor(&mut self) {
        self.selected = self
            .selected
            .min(self.visible_fields().len().saturating_sub(1));
    }
    pub fn next_field(&mut self) {
        let len = self.visible_fields().len();
        if len > 0 {
            self.selected = (self.selected + 1) % len;
        }
    }
    pub fn previous_field(&mut self) {
        let len = self.visible_fields().len();
        if len > 0 {
            self.selected = (self.selected + len - 1) % len;
        }
    }
    pub fn is_toggle(&self) -> bool {
        matches!(
            self.field(),
            FormField::Calendar
                | FormField::AllDay
                | FormField::Availability
                | FormField::Recurrence
                | FormField::RecurrenceInterval
                | FormField::RecurrenceEnds
        )
    }

    /// Gives the text of the selected field.
    pub fn value(&self, calendars: &[CalendarInfo]) -> String {
        self.value_of(self.field(), calendars)
    }

    /// Gives the text of any field, so that the renderer needs no copy of the form per row.
    pub fn value_of(&self, field: FormField, calendars: &[CalendarInfo]) -> String {
        match field {
            FormField::Title => self.title.clone(),
            FormField::Calendar => calendars
                .get(self.calendar_index)
                .map(|c| c.title.clone())
                .unwrap_or_default(),
            FormField::Start => self.start.clone(),
            FormField::End => self.end.clone(),
            FormField::AllDay => if self.all_day { "yes" } else { "no" }.into(),
            FormField::Location => self.location.clone(),
            FormField::Notes => self.notes.clone(),
            FormField::Url => self.url.clone(),
            FormField::Alarms => self.alarm_state.display_in_timezone(&self.time_zone),
            FormField::Recurrence => self.recurrence.picker_label().into(),
            FormField::RecurrenceInterval => match &self.recurrence {
                RecurrenceEditorState::Structured(data) => data.rule.interval.to_string(),
                RecurrenceEditorState::None => "—".into(),
                RecurrenceEditorState::Unsupported { .. } => "protected".into(),
            },
            FormField::Weekdays => self.weekday_display(),
            FormField::RecurrenceEnds => match &self.recurrence {
                RecurrenceEditorState::Structured(data) => match data.end_mode {
                    RecurrenceEndMode::Never => "Never",
                    RecurrenceEndMode::OnDate => "On date",
                    RecurrenceEndMode::AfterOccurrences => "After occurrences",
                    RecurrenceEndMode::InvalidExisting => "Existing condition is invalid",
                }
                .into(),
                RecurrenceEditorState::None | RecurrenceEditorState::Unsupported { .. } => {
                    String::new()
                }
            },
            FormField::RecurrenceEndDate => match &self.recurrence {
                RecurrenceEditorState::Structured(data) => data.end_date_buffer.clone(),
                RecurrenceEditorState::None | RecurrenceEditorState::Unsupported { .. } => {
                    String::new()
                }
            },
            FormField::RecurrenceOccurrences => match &self.recurrence {
                RecurrenceEditorState::Structured(data) => data.occurrence_count_buffer.clone(),
                RecurrenceEditorState::None | RecurrenceEditorState::Unsupported { .. } => {
                    String::new()
                }
            },
            FormField::TimeZone => self.time_zone.clone(),
            FormField::Availability => self.availability.to_string(),
            FormField::Scope => match self.span {
                EventSpan::ThisEvent => "this event",
                EventSpan::FutureEvents => "this and future events",
            }
            .into(),
        }
    }

    fn text_mut(&mut self) -> Option<&mut String> {
        match self.field() {
            FormField::Title => Some(&mut self.title),
            FormField::Start => Some(&mut self.start),
            FormField::End => Some(&mut self.end),
            FormField::Location => Some(&mut self.location),
            FormField::Notes => Some(&mut self.notes),
            FormField::Url => Some(&mut self.url),
            FormField::TimeZone => Some(&mut self.time_zone),
            _ => None,
        }
    }
    /// Gives the start date of the timed buffer in the zone of `clock`, or today when the
    /// buffer does not parse.
    fn start_date_or_today(&self, clock: Clock) -> NaiveDate {
        let zone = clock.zone();
        parse_local(&self.start, zone).map_or_else(
            |_| clock.today(),
            |date| date.with_timezone(&zone).date_naive(),
        )
    }

    pub fn push(&mut self, character: char, clock: Clock) -> bool {
        if self.field() == FormField::Alarms {
            return false;
        }
        if self.field() == FormField::RecurrenceEndDate {
            let event_start = self.start_date_or_today(clock);
            if let RecurrenceEditorState::Structured(data) = &mut self.recurrence
                && data.end_mode == RecurrenceEndMode::OnDate
            {
                data.end_date_buffer.push(character);
                data.refresh_end_date_validation(event_start);
            }
            return true;
        }
        if self.field() == FormField::RecurrenceOccurrences {
            if let RecurrenceEditorState::Structured(data) = &mut self.recurrence
                && data.end_mode == RecurrenceEndMode::AfterOccurrences
            {
                data.occurrence_count_buffer.push(character);
                data.refresh_occurrence_count_validation();
            }
            return true;
        }
        if let Some(text) = self.text_mut() {
            text.push(character);
            return true;
        }
        false
    }
    pub fn backspace(&mut self, clock: Clock) -> bool {
        if self.field() == FormField::Alarms {
            return false;
        }
        if self.field() == FormField::RecurrenceEndDate {
            let event_start = self.start_date_or_today(clock);
            if let RecurrenceEditorState::Structured(data) = &mut self.recurrence
                && data.end_mode == RecurrenceEndMode::OnDate
            {
                data.end_date_buffer.pop();
                data.refresh_end_date_validation(event_start);
            }
            return true;
        }
        if self.field() == FormField::RecurrenceOccurrences {
            if let RecurrenceEditorState::Structured(data) = &mut self.recurrence
                && data.end_mode == RecurrenceEndMode::AfterOccurrences
            {
                data.occurrence_count_buffer.pop();
                data.refresh_occurrence_count_validation();
            }
            return true;
        }
        if let Some(text) = self.text_mut() {
            text.pop();
            return true;
        }
        false
    }

    /// Switches the all-day value. The text and the alarm state follow, so that a switch back
    /// gives the values of the user again.
    fn toggle_all_day(&mut self) {
        self.all_day = !self.all_day;
        self.all_day_switched = !self.all_day_switched;
        self.switch_all_day_text();
        if !self.all_day {
            if let Some(alarm_state) = self.all_day_alarm_backup.take() {
                self.alarm_state = alarm_state;
            }
        } else if self.alarm_state.has_relative_alarm() {
            // A relative alarm counts from midnight on an all-day event. Absolute alarms stay.
            let replacement = if self.id.is_some() {
                AlarmEditorState::ProtectedExisting
            } else {
                AlarmEditorState::from_existing(&[])
            };
            self.all_day_alarm_backup = Some(std::mem::replace(&mut self.alarm_state, replacement));
        }
    }

    /// Turns the timed text into dates and back. Without a timed backup, the timed text of an
    /// all-day event starts at 09:00, because a timed event needs a time.
    fn switch_all_day_text(&mut self) {
        if self.all_day {
            // A legacy all-day event without trusted dates keeps its timed text, because its
            // save keeps the time.
            let legacy = !matches!(self.editor_mode, EditorMode::Create)
                && self.all_day_editor.is_none()
                && !self.all_day_switched;
            if legacy {
                return;
            }
            if let (Some(start), Some(end)) = (
                form_calendar_date(&self.start),
                form_calendar_date(&self.end),
            ) {
                let (start, end) = (start.to_string(), end.to_string());
                if (&start, &end) != (&self.start, &self.end) {
                    let timed = (
                        std::mem::replace(&mut self.start, start),
                        std::mem::replace(&mut self.end, end),
                    );
                    self.all_day_timed_backup = Some(timed);
                }
            }
        } else if let Some((start, end)) = self.all_day_timed_backup.take() {
            self.start = start;
            self.end = end;
        } else if let (Ok(start), Ok(end)) = (
            NaiveDate::parse_from_str(self.start.trim(), "%Y-%m-%d"),
            NaiveDate::parse_from_str(self.end.trim(), "%Y-%m-%d"),
        ) {
            self.start = format!("{start} 09:00");
            self.end = format!("{end} 10:00");
        }
    }

    pub fn adjust(&mut self, direction: i32, calendars: &[CalendarInfo], clock: Clock) {
        match self.field() {
            FormField::Calendar if !calendars.is_empty() => {
                for _ in 0..calendars.len() {
                    self.calendar_index = if direction < 0 {
                        (self.calendar_index + calendars.len() - 1) % calendars.len()
                    } else {
                        (self.calendar_index + 1) % calendars.len()
                    };
                    if calendars[self.calendar_index].is_writable {
                        break;
                    }
                }
            }
            FormField::AllDay => self.toggle_all_day(),
            FormField::Availability => {
                // The four editable values form a ring; any other value restarts at Busy.
                let ring = [
                    Availability::Busy,
                    Availability::Free,
                    Availability::Tentative,
                    Availability::Unavailable,
                ];
                let step = if direction < 0 { ring.len() - 1 } else { 1 };
                self.availability = ring
                    .iter()
                    .position(|value| *value == self.availability)
                    .map_or(Availability::Busy, |index| {
                        ring[(index + step) % ring.len()]
                    });
            }
            FormField::Recurrence => {
                let date = NaiveDateTime::parse_from_str(&self.start, "%Y-%m-%d %H:%M")
                    .map_or_else(|_| clock.today(), |value| value.date());
                self.recurrence.cycle_mode(direction, date);
                if let RecurrenceEditorState::Structured(data) = &self.recurrence {
                    if data.rule.frequency == RecurrenceFrequency::Weekly {
                        self.weekday_selection = data
                            .rule
                            .days_of_week
                            .iter()
                            .filter_map(|day| WeekdayCursor::from_code(day))
                            .collect();
                        self.weekday_cursor = self
                            .weekday_selection
                            .iter()
                            .next()
                            .copied()
                            .unwrap_or_else(|| WeekdayCursor::from_weekday(date.weekday()));
                    } else {
                        self.weekday_selection.clear();
                    }
                }
                self.normalize_cursor();
            }
            FormField::RecurrenceInterval => {
                if let RecurrenceEditorState::Structured(data) = &mut self.recurrence {
                    data.rule.interval = if direction < 0 {
                        data.rule.interval.saturating_sub(1).max(1)
                    } else {
                        data.rule.interval.saturating_add(1)
                    };
                }
            }
            FormField::RecurrenceEnds => {
                if let RecurrenceEditorState::Structured(data) = &mut self.recurrence {
                    data.cycle_end_mode(direction);
                    self.normalize_cursor();
                }
            }
            FormField::Weekdays => self.weekday_cursor = self.weekday_cursor.move_by(direction),
            // Recurrence scope (`FormField::Scope`) is selected in the dedicated
            // modal before an edit/delete mutation. It intentionally is not editable here.
            _ => {}
        }
    }

    /// Sends no zone for a floating event whose zone field the user did not change.
    fn draft_time_zone(&self) -> String {
        let zone = self.time_zone.trim();
        if self.fallback_time_zone.as_deref().map(str::trim) == Some(zone) {
            String::new()
        } else {
            zone.into()
        }
    }

    pub fn to_draft(
        &self,
        calendars: &[CalendarInfo],
        clock: Clock,
    ) -> Result<(EventDraft, EventSpan, AlarmMutation), String> {
        if matches!(self.editor_mode, EditorMode::Edit { .. }) && self.id.is_none() {
            return Err("Event provider identity is unavailable; refresh before editing".into());
        }
        if self.title.trim().is_empty() && self.blank_title == BlankTitle::Required {
            return Err("Title is required".into());
        }
        let calendar = calendars
            .get(self.calendar_index)
            .ok_or("Select a calendar")?;
        if !calendar.is_writable {
            return Err("Selected calendar is read-only".into());
        }
        let (time, recurrence_start) =
            if matches!(self.editor_mode, EditorMode::Duplicate { .. }) && self.all_day {
                let state = self
                    .all_day_editor
                    .as_ref()
                    .ok_or("Cannot safely duplicate legacy all-day event until refreshed")?;
                (
                    EventTimeInput::all_day(state.original_start, state.original_end_exclusive)?,
                    state.original_start,
                )
            } else if matches!(self.editor_mode, EditorMode::Create) && self.all_day {
                let start_date = NaiveDate::parse_from_str(self.start.trim(), "%Y-%m-%d")
                    .ok()
                    .ok_or("All-day start date must use YYYY-MM-DD")?;
                let inclusive_end = NaiveDate::parse_from_str(self.end.trim(), "%Y-%m-%d")
                    .ok()
                    .ok_or("All-day end date must use YYYY-MM-DD")?;
                if inclusive_end < start_date {
                    return Err("All-day end date must not be before start date".into());
                }
                let end_date_exclusive = inclusive_end
                    .checked_add_signed(Duration::days(1))
                    .ok_or("All-day end date is out of range")?;
                (
                    EventTimeInput::all_day(start_date, end_date_exclusive)?,
                    start_date,
                )
            } else {
                let (start, end) = if self.all_day
                    && let Some(state) = &self.all_day_editor
                {
                    (
                        state.original_start.and_time(NaiveTime::MIN).and_utc(),
                        state
                            .original_end_exclusive
                            .and_time(NaiveTime::MIN)
                            .and_utc(),
                    )
                } else if self.all_day && self.all_day_switched {
                    // A timed event that became all-day. `ReplaceAllDay` carries the dates;
                    // the update payload needs instants, so they come from the same dates.
                    let (start_date, end_date_exclusive) = self.all_day_text_dates()?;
                    (
                        start_date.and_time(NaiveTime::MIN).and_utc(),
                        end_date_exclusive.and_time(NaiveTime::MIN).and_utc(),
                    )
                } else {
                    let zone = clock.zone();
                    (
                        parse_local(&self.start, zone)?,
                        parse_local(&self.end, zone)?,
                    )
                };
                if end <= start {
                    return Err("End must be after start".into());
                }
                (
                    if self.all_day {
                        EventTimeInput::legacy_all_day_unknown(start, end)?
                    } else {
                        EventTimeInput::timed(start, end)?
                    },
                    start.with_timezone(&clock.zone()).date_naive(),
                )
            };
        let url = self.url.trim();
        if !url.is_empty() && !url.contains("://") {
            return Err("URL must include a scheme, such as https://".into());
        }
        let updating = self.id.is_some();
        let (alarms, alarm_mutation) = self.alarm_state.draft_alarms_and_mutation(updating)?;
        Ok((
            EventDraft {
                id: self.id.clone(),
                occurrence_id: self.occurrence_id.clone(),
                occurrence_start: self.occurrence_start,
                occurrence_calendar_id: self.occurrence_calendar_id.clone(),
                calendar_id: calendar.id.clone(),
                title: self.title.trim().into(),
                time,
                location: self.location.trim().into(),
                notes: self.notes.trim().into(),
                url: url.into(),
                time_zone: self.draft_time_zone(),
                availability: self.availability,
                // Public EventKit exposes attendees as read-only. Preserve them
                // on the native object and never offer unsupported editing here.
                attendees: vec![],
                alarms,
                recurrence: self
                    .rules_for_save(recurrence_start, event_zone(&self.time_zone, clock))?,
            },
            self.span,
            alarm_mutation,
        ))
    }

    /// Reads the date text of an all-day form as a start date and an exclusive end date.
    fn all_day_text_dates(&self) -> Result<(NaiveDate, NaiveDate), String> {
        let start = NaiveDate::parse_from_str(self.start.trim(), "%Y-%m-%d")
            .ok()
            .ok_or("All-day start date must use YYYY-MM-DD")?;
        let inclusive_end = NaiveDate::parse_from_str(self.end.trim(), "%Y-%m-%d")
            .ok()
            .ok_or("All-day end date must use YYYY-MM-DD")?;
        if inclusive_end < start {
            return Err("All-day end date must not be before start date".into());
        }
        let end_exclusive = inclusive_end
            .checked_add_signed(Duration::days(1))
            .ok_or("All-day end date is out of range")?;
        Ok((start, end_exclusive))
    }

    fn time_mutation(&self) -> Result<EventTimeMutation, String> {
        if self.all_day
            && let Some(state) = &self.all_day_editor
        {
            let start = NaiveDate::parse_from_str(self.start.trim(), "%Y-%m-%d")
                .ok()
                .ok_or("All-day start date must use YYYY-MM-DD")?;
            let inclusive_end = NaiveDate::parse_from_str(self.end.trim(), "%Y-%m-%d")
                .ok()
                .ok_or("All-day end date must use YYYY-MM-DD")?;
            if inclusive_end < start {
                return Err("All-day end date must not be before start date".into());
            }
            let end_exclusive = inclusive_end
                .checked_add_signed(Duration::days(1))
                .ok_or("All-day end date is out of range")?;
            return Ok(
                if (start, end_exclusive) == (state.original_start, state.original_end_exclusive) {
                    EventTimeMutation::Preserve
                } else {
                    EventTimeMutation::ReplaceAllDay {
                        start_date: start,
                        end_date_exclusive: end_exclusive,
                    }
                },
            );
        }
        if self.id.is_some() && self.all_day && self.all_day_switched {
            // A timed event became all-day. `Preserve` keeps `isAllDay`, so the dates must go.
            let (start_date, end_date_exclusive) = self.all_day_text_dates()?;
            return Ok(EventTimeMutation::ReplaceAllDay {
                start_date,
                end_date_exclusive,
            });
        }
        // A legacy all-day event without trusted dates keeps its time. Every other update
        // sends its timed range, which also ends the all-day state of a switched event.
        Ok(if self.id.is_some() && self.all_day {
            EventTimeMutation::Preserve
        } else {
            EventTimeMutation::ReplaceLegacy
        })
    }
}

impl EventForm {
    fn weekday_display(&self) -> String {
        WeekdayCursor::ALL
            .iter()
            .map(|day| {
                let selected = self.weekday_selection.contains(day);
                let cursor = *day == self.weekday_cursor;
                format!(
                    "{}{}{}{}",
                    if cursor { ">" } else { " " },
                    if selected { "[" } else { "" },
                    match day {
                        WeekdayCursor::Monday => "Mon",
                        WeekdayCursor::Tuesday => "Tue",
                        WeekdayCursor::Wednesday => "Wed",
                        WeekdayCursor::Thursday => "Thu",
                        WeekdayCursor::Friday => "Fri",
                        WeekdayCursor::Saturday => "Sat",
                        WeekdayCursor::Sunday => "Sun",
                    },
                    if selected { "]" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
    }
    fn toggle_weekday(&mut self) {
        if !self.weekday_selection.insert(self.weekday_cursor) {
            self.weekday_selection.remove(&self.weekday_cursor);
        }
    }
    fn rules_for_save(
        &self,
        event_start: NaiveDate,
        zone: ClockZone,
    ) -> Result<Vec<RecurrenceRule>, String> {
        let mut state = self.recurrence.clone();
        if let RecurrenceEditorState::Structured(data) = &mut state
            && data.rule.frequency == RecurrenceFrequency::Weekly
        {
            data.rule.days_of_week = self
                .weekday_selection
                .iter()
                .map(|day| day.code().into())
                .collect();
        }
        state
            .to_rules(event_start, zone)
            .map_err(|error| error.to_string())
    }
}

/// Gives the zone of an event, or the zone of the app clock for an event without a valid zone.
fn event_zone(time_zone: &str, clock: Clock) -> ClockZone {
    time_zone
        .trim()
        .parse::<chrono_tz::Tz>()
        .map_or_else(|_| clock.zone(), ClockZone::Named)
}

/// Parses a date and time buffer in the zone of the app clock.
fn parse_local(text: &str, zone: ClockZone) -> Result<DateTime<Utc>, String> {
    let naive = NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M")
        .ok()
        .ok_or_else(|| "Date/time must use YYYY-MM-DD HH:MM".to_owned())?;
    zone.from_local_datetime(&naive)
        .single()
        .map(|d| d.with_timezone(&Utc))
        .ok_or_else(|| "Date/time is ambiguous or invalid in the local time zone".into())
}

/// Extracts the calendar date shown by either the existing timed editor buffer
/// or the all-day create buffer. This is UI parsing only; it never creates an
/// instant for an all-day event.
fn form_calendar_date(text: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d")
        .ok()
        .or_else(|| {
            NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M")
                .ok()
                .map(|date_time| date_time.date())
        })
}

#[cfg(test)]
mod tests;
