use super::*;
/// Copies the `EventKit` predicate limit: a span longer than four years loses its tail.
/// A request that starts at or after `fail_from` fails.
struct FourYearBackend {
    inner: MockBackend,
    fail_from: Timestamp,
}

#[async_trait::async_trait]
impl CalendarBackend for FourYearBackend {
    async fn authorization_status(
        &self,
    ) -> Result<crate::model::AuthorizationStatus, crate::backend::BackendError> {
        self.inner.authorization_status().await
    }
    async fn request_access(
        &self,
    ) -> Result<crate::model::AuthorizationStatus, crate::backend::BackendError> {
        self.inner.request_access().await
    }
    async fn calendars(
        &self,
    ) -> Result<Vec<crate::model::CalendarInfo>, crate::backend::BackendError> {
        self.inner.calendars().await
    }
    async fn calendar_capabilities(
        &self,
    ) -> Result<crate::model::CalendarCapabilities, crate::backend::BackendError> {
        self.inner.calendar_capabilities().await
    }
    async fn calendar_sources(
        &self,
    ) -> Result<Vec<crate::model::CalendarSource>, crate::backend::BackendError> {
        self.inner.calendar_sources().await
    }
    async fn create_calendar(
        &self,
        request: crate::model::CreateCalendarRequest,
    ) -> Result<crate::model::CreateCalendarResponse, crate::backend::BackendError> {
        self.inner.create_calendar(request).await
    }
    async fn rename_calendar(
        &self,
        request: crate::model::RenameCalendarRequest,
    ) -> Result<crate::model::RenameCalendarResponse, crate::backend::BackendError> {
        self.inner.rename_calendar(request).await
    }
    async fn set_calendar_color(
        &self,
        request: crate::model::SetCalendarColorRequest,
    ) -> Result<crate::model::SetCalendarColorResponse, crate::backend::BackendError> {
        self.inner.set_calendar_color(request).await
    }
    async fn delete_calendar(
        &self,
        request: crate::model::DeleteCalendarRequest,
    ) -> Result<crate::model::DeleteCalendarResponse, crate::backend::BackendError> {
        self.inner.delete_calendar(request).await
    }
    async fn events(
        &self,
        start: Timestamp,
        end: Timestamp,
        calendar_ids: &[String],
    ) -> Result<Vec<Event>, crate::backend::BackendError> {
        if start >= self.fail_from {
            return Err(crate::backend::BackendError::Unavailable(
                "chunk failure".into(),
            ));
        }
        let end = end.min(start + SignedDuration::from_hours(24 * (4 * 365)));
        self.inner.events(start, end, calendar_ids).await
    }
    async fn create_event(
        &self,
        event: crate::model::EventDraft,
    ) -> Result<Event, crate::backend::BackendError> {
        self.inner.create_event(event).await
    }
    async fn update_event(
        &self,
        event: crate::model::EventDraft,
        span: crate::model::EventSpan,
        alarms: crate::model::AlarmMutation,
        time_mutation: crate::model::EventTimeMutation,
    ) -> Result<Event, crate::backend::BackendError> {
        self.inner
            .update_event(event, span, alarms, time_mutation)
            .await
    }
    async fn delete_event(
        &self,
        target: crate::model::EventMutationTarget,
        span: crate::model::EventSpan,
    ) -> Result<(), crate::backend::BackendError> {
        self.inner.delete_event(target, span).await
    }
    async fn respond_to_invitation(
        &self,
        id: &str,
        response: crate::model::InvitationResponse,
    ) -> Result<(), crate::backend::BackendError> {
        self.inner.respond_to_invitation(id, response).await
    }
    fn subscribe_changes(&self) -> tokio::sync::broadcast::Receiver<()> {
        self.inner.subscribe_changes()
    }
    fn subscribe_backend_state(
        &self,
    ) -> tokio::sync::broadcast::Receiver<crate::backend::BackendState> {
        self.inner.subscribe_backend_state()
    }
}

#[tokio::test]
async fn a_long_refresh_keeps_the_events_after_year_four_and_records_only_fetched_chunks() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let start: Timestamp = "2026-01-01T00:00:00Z".parse().unwrap();
    let year = SignedDuration::from_hours(365 * 24);
    let inner = MockBackend::seeded();
    let mut late = two_days_of_events().await.remove(0);
    late.id = "year-five".into();
    late.start = start + year * 5;
    late.end = late.start + SignedDuration::from_hours(1);
    inner.set_events_for_test(vec![late]);
    let succeeding = FourYearBackend {
        inner,
        fail_from: start + year * 100,
    };
    let snapshot = RangeLoader::new(Arc::new(succeeding), cache.clone())
        .refresh_range(request(start, start + year * 6))
        .await
        .unwrap();
    assert!(snapshot.events.iter().any(|event| event.id == "year-five"));
    assert!(cache.range_is_fetched(start, start + year * 6).unwrap());

    let failing = FourYearBackend {
        inner: MockBackend::seeded(),
        fail_from: start + year * 9,
    };
    let error = RangeLoader::new(Arc::new(failing), cache.clone())
        .ensure_range(request(start, start + year * 12))
        .await
        .unwrap_err();
    assert!(error.contains("chunk failure"), "{error}");
    assert!(cache.range_is_fetched(start, start + year * 9).unwrap());
    assert!(
        !cache
            .range_is_fetched(start + year * 9, start + year * 10)
            .unwrap()
    );
}
