import EventKit
import Foundation

extension CalendarService {
    /// Lists the accounts that can hold calendars, with the error codes of the calendar requests.
    func calendarSources() throws -> [[String: Any]] {
        do {
            try requireReadAccess()
        } catch let error as ServiceFailure {
            let code: CalendarErrorCode =
                error.code == "permissionDenied" ? .permissionDenied : .internalError
            throw CalendarFailure(
                code: code,
                message: code == .permissionDenied
                    ? "Calendar access denied" : "Calendar source discovery failed")
        }
        return store.sources.map(sourceJSON)
    }

    /// Creates a calendar in a source that already holds a writable calendar.
    ///
    /// EventKit has no public flag for calendar creation on a source. A writable calendar in the
    /// source is the best sign that the account accepts a new one.
    func createCalendar(_ params: [String: Any]) throws -> [String: Any] {
        try requireCalendarAccess()
        guard let input = params["calendar"] as? [String: Any],
            let title = input["title"] as? String,
            !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else {
            throw CalendarFailure(code: .invalidTitle, message: "Calendar title is required")
        }
        guard let sourceID = input["sourceId"] as? String,
            let source = store.sources.first(where: { $0.sourceIdentifier == sourceID })
        else {
            throw CalendarFailure(code: .sourceNotFound, message: "Calendar source was not found")
        }
        guard
            store.calendars(for: .event).contains(where: {
                $0.source.sourceIdentifier == source.sourceIdentifier
                    && $0.allowsContentModifications
            })
        else {
            throw CalendarFailure(
                code: .sourceUnavailable,
                message: "Calendar source does not allow calendar creation")
        }
        guard let colorText = input["color"] as? String, let color = parseCalendarColor(colorText)
        else {
            throw CalendarFailure(code: .invalidColor, message: "Color must use #RRGGBB")
        }
        let calendar = EKCalendar(for: .event, eventStore: store)
        calendar.source = source
        calendar.title = title.trimmingCharacters(in: .whitespacesAndNewlines)
        calendar.cgColor = color
        do { try store.saveCalendar(calendar, commit: true) } catch {
            throw CalendarFailure(
                code: .cannotModifyMetadata, message: "Calendar could not be created")
        }
        return calendarJSON(calendar)
    }

    func renameCalendar(_ params: [String: Any]) throws -> [String: Any] {
        try requireCalendarAccess()
        let (input, _, calendar) = try targetCalendar(params)
        guard let title = input["title"] as? String,
            !title.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else {
            throw CalendarFailure(code: .invalidTitle, message: "Calendar title is required")
        }
        // EventKit has no public flag for calendar metadata. `allowsContentModifications` is the
        // closest one. Deletion has its own rule in `supportsCalendarDeletion`.
        guard calendar.allowsContentModifications else {
            throw CalendarFailure(
                code: .cannotModifyMetadata, message: "Calendar metadata cannot be modified")
        }
        calendar.title = title.trimmingCharacters(in: .whitespacesAndNewlines)
        do {
            try store.saveCalendar(calendar, commit: true)
        } catch {
            throw CalendarFailure(
                code: .cannotModifyMetadata, message: "Calendar could not be renamed")
        }
        return calendarJSON(calendar)
    }

    func setCalendarColor(_ params: [String: Any]) throws -> [String: Any] {
        try requireCalendarAccess()
        let (input, _, calendar) = try targetCalendar(params)
        guard calendar.allowsContentModifications else {
            throw CalendarFailure(
                code: .cannotModifyMetadata, message: "Calendar metadata cannot be modified")
        }
        guard let colorText = input["color"] as? String, let color = parseCalendarColor(colorText)
        else {
            throw CalendarFailure(code: .invalidColor, message: "Color must use #RRGGBB")
        }
        calendar.cgColor = color
        do {
            try store.saveCalendar(calendar, commit: true)
        } catch {
            throw CalendarFailure(
                code: .cannotModifyMetadata, message: "Calendar color could not be changed")
        }
        return calendarJSON(calendar)
    }

    func deleteCalendar(_ params: [String: Any]) throws -> [String: Any] {
        try requireCalendarAccess()
        let (_, calendarID, calendar) = try targetCalendar(params)
        guard supportsCalendarDeletion(calendar) else {
            throw CalendarFailure(
                code: .unsupported, message: "Calendar source does not support deletion")
        }
        guard calendarPermissions(calendar)["canDelete"] == true else {
            throw CalendarFailure(code: .cannotDelete, message: "Calendar cannot be deleted")
        }
        do {
            try store.removeCalendar(calendar, commit: true)
        } catch {
            throw CalendarFailure(code: .cannotDelete, message: "Calendar could not be deleted")
        }
        return ["calendarId": calendarID]
    }

    /// Reports each access failure with the `permission_denied` code of the calendar requests.
    private func requireCalendarAccess() throws {
        do {
            try requireReadAccess()
        } catch {
            throw CalendarFailure(code: .permissionDenied, message: "Calendar access denied")
        }
    }

    /// Gives the request input, the calendar ID and the calendar that a request changes.
    private func targetCalendar(_ params: [String: Any]) throws -> (
        [String: Any], String, EKCalendar
    ) {
        guard let input = params["calendar"] as? [String: Any],
            let calendarID = input["calendarId"] as? String,
            let calendar = store.calendar(withIdentifier: calendarID)
        else {
            throw CalendarFailure(code: .notFound, message: "Calendar was not found")
        }
        return (input, calendarID, calendar)
    }
}
