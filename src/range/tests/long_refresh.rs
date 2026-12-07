use super::*;
/// Copies the `EventKit` predicate limit: a span longer than four years loses its tail.
///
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
    async fn fetch_events(
        &self,
        mut request: FetchRequest,
        calendar_ids: &[String],
    ) -> Result<Vec<Event>, crate::backend::BackendError> {
        let start = request.instant_range.start;
        if start >= self.fail_from {
            return Err(crate::backend::BackendError::Unavailable(
                "chunk failure".into(),
            ));
        }
        let limit = start + SignedDuration::from_hours(24 * (4 * 365));
        request.instant_range.end = request.instant_range.end.min(limit);
        self.inner.fetch_events(request, calendar_ids).await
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
    let (snapshot, _) = RangeLoader::new(Arc::new(succeeding), cache.clone())
        .refresh_range(request(start, start + year * 6))
        .await
        .unwrap();
    assert!(snapshot.events.iter().any(|event| event.id == "year-five"));
    assert!(cache.range_is_fetched(start, start + year * 6).unwrap());

    let failing = FourYearBackend {
        inner: MockBackend::seeded(),
        fail_from: start + year * 9,
    };
    let (_, error) = RangeLoader::new(Arc::new(failing), cache.clone())
        .ensure_range(request(start, start + year * 12))
        .await
        .unwrap()
        .unwrap();
    let error = error.unwrap();
    assert!(error.contains("chunk failure"), "{error}");
    assert!(cache.range_is_fetched(start, start + year * 9).unwrap());
    assert!(
        !cache
            .range_is_fetched(start + year * 9, start + year * 10)
            .unwrap()
    );
}

#[tokio::test]
async fn a_refresh_that_fails_on_the_first_range_forgets_only_its_coverage() {
    let directory = tempfile::tempdir().unwrap();
    let cache = Cache::open(directory.path().join("cache.db")).unwrap();
    let start: Timestamp = "2026-01-01T00:00:00Z".parse().unwrap();
    let year = SignedDuration::from_hours(365 * 24);
    let range = |index: i32| DateRange {
        start: start + year * index,
        end: start + year * (index + 1),
    };
    cache.replace_events(start, start + year * 3, &[]).unwrap();
    let failing = FourYearBackend {
        inner: MockBackend::seeded(),
        fail_from: start + year * 2,
    };
    // The helper fails on the first range (the third year) and loads the other two.
    let (_, error) = RangeLoader::new(Arc::new(failing), cache.clone())
        .refresh_ranges(vec![range(2), range(0), range(1)])
        .await
        .unwrap();
    assert!(error.unwrap().contains("chunk failure"));
    assert!(
        !cache
            .range_is_fetched(range(2).start, range(2).end)
            .unwrap()
    );
    assert!(cache.range_is_fetched(start, start + year * 2).unwrap());
}
