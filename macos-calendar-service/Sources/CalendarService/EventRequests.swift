import EventKit
import Foundation

extension CalendarService {
    /// Lists the events that overlap a UTC range.
    ///
    /// A v2 request can also carry `fetchRequest.allDayRange` with floating calendar dates. The
    /// helper reads only the UTC start and end. The two forms are not interchangeable, so the
    /// helper does not convert one into the other.
    func fetchEvents(_ params: [String: Any]) throws -> [[String: Any]] {
        try requireReadAccess()
        guard let start = date(params["start"]), let end = date(params["end"]), start < end else {
            throw ServiceFailure("invalid", "fetchEvents requires a valid start and end")
        }
        let ids = params["calendarIds"] as? [String] ?? []
        return eventsInCalendars(ids, lookup: store.calendar(withIdentifier:)) { calendars in
            let predicate = store.predicateForEvents(
                withStart: start, end: end, calendars: calendars)
            return store.events(matching: predicate).map(eventJSON)
        }
    }

    /// Runs `fetch` with the requested calendars, or with nil for all calendars.
    ///
    /// EventKit can read an empty calendar list as all calendars. A request whose calendars do
    /// not exist gets no events.
    func eventsInCalendars<Item>(
        _ ids: [String], lookup: (String) -> EKCalendar?, fetch: ([EKCalendar]?) -> [Item]
    ) -> [Item] {
        if ids.isEmpty { return fetch(nil) }
        let calendars = ids.compactMap(lookup)
        return calendars.isEmpty ? [] : fetch(calendars)
    }

    func createEvent(_ params: [String: Any]) throws -> [String: Any] {
        guard let input = params["event"] as? [String: Any] else {
            throw ServiceFailure("invalid", "missing event")
        }
        let event = EKEvent(eventStore: store)
        try apply(input, to: event, creating: true, alarmMutation: nil)
        try store.save(event, span: .thisEvent, commit: true)
        return eventJSON(event)
    }

    /// Updates one occurrence, or the occurrence and the future occurrences.
    ///
    /// The lookup uses `occurrenceCalendarId` when it is present, because a move to another
    /// calendar sends the new calendar in `calendarId`.
    func updateEvent(_ params: [String: Any]) throws -> [String: Any] {
        guard let input = params["event"] as? [String: Any], let id = input["id"] as? String else {
            throw ServiceFailure("invalid", "missing event id")
        }
        var target = input
        target["id"] = id
        target["calendarId"] = input["occurrenceCalendarId"] ?? input["calendarId"]
        let event = try mutationEvent(target)
        try apply(
            input, to: event, creating: false,
            alarmMutation: params["alarmMutation"] as? [String: Any],
            timeMutation: params["timeMutation"] as? [String: Any])
        try store.save(event, span: span(params["span"]), commit: true)
        return eventJSON(event)
    }

    /// Deletes one occurrence, or the occurrence and the future occurrences.
    func deleteEvent(_ params: [String: Any]) throws -> NSNull {
        let event = try mutationEvent(params)
        try store.remove(event, span: span(params["span"]), commit: true)
        return NSNull()
    }

    /// Finds the occurrence that a mutation changes.
    ///
    /// All occurrences of a series can share one event ID, so the start of the occurrence picks
    /// the correct one. A window of one second around that start keeps the query small.
    private func mutationEvent(_ params: [String: Any]) throws -> EKEvent {
        // The occurrence ID of `eventJSON` is a cache key with a start that can be stale. The
        // lookup takes only `providerId`, so a mix-up fails with a clear error.
        if let id = params["id"] as? String, id.hasPrefix("occ-v1:") {
            throw ServiceFailure("invalid", "event mutation needs the providerId, not the id")
        }
        guard let id = params["id"] as? String,
            let calendarID = params["calendarId"] as? String,
            let occurrenceStart = date(params["occurrenceStart"]),
            let calendar = store.calendar(withIdentifier: calendarID)
        else {
            throw ServiceFailure("notFound", "event mutation target is unavailable")
        }
        let predicate = store.predicateForEvents(
            withStart: occurrenceStart.addingTimeInterval(-1),
            end: occurrenceStart.addingTimeInterval(1),
            calendars: [calendar]
        )
        guard
            let event = store.events(matching: predicate).first(where: {
                $0.eventIdentifier == id
                    && abs($0.startDate.timeIntervalSince(occurrenceStart)) < 0.001
            })
        else {
            throw ServiceFailure("notFound", "event occurrence is unavailable")
        }
        return event
    }

    /// Gives the scope of a change to a recurring event.
    ///
    /// Each value other than `futureEvents` changes only the one occurrence.
    private func span(_ value: Any?) -> EKSpan {
        (value as? String) == "futureEvents" ? .futureEvents : .thisEvent
    }
}
