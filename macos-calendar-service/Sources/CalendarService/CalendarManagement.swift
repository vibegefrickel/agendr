import EventKit
import Foundation

extension CalendarService {
    /// Maps an access failure to `permission_denied` instead of the generic service code.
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

    /// Prevents different title handling in calendar creation and renaming.
    private func calendarTitle(_ input: [String: Any]) throws -> String {
        let title = (input["title"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let title, !title.isEmpty else {
            throw CalendarFailure(code: .invalidTitle, message: "Calendar title is required")
        }
        return title
    }

    func createCalendar(_ params: [String: Any]) throws -> [String: Any] {
        try requireCalendarAccess()
        guard let input = params["calendar"] as? [String: Any] else {
            throw CalendarFailure(code: .invalidTitle, message: "Calendar title is required")
        }
        let title = try calendarTitle(input)
        guard let sourceID = input["sourceId"] as? String,
            let source = store.sources.first(where: { $0.sourceIdentifier == sourceID })
        else {
            throw CalendarFailure(code: .sourceNotFound, message: "Calendar source was not found")
        }
        guard sourceIsWritable(source) else {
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
        calendar.title = title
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
        let title = try calendarTitle(input)
        // EventKit has no public flag for calendar metadata. `allowsContentModifications` is the
        // closest one. Deletion has its own rule in `supportsCalendarDeletion`.
        guard calendar.allowsContentModifications else {
            throw CalendarFailure(
                code: .cannotModifyMetadata, message: "Calendar metadata cannot be modified")
        }
        calendar.title = title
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

    /// Maps an access failure to `permission_denied` instead of the generic service code.
    private func requireCalendarAccess() throws {
        do {
            try requireReadAccess()
        } catch {
            throw CalendarFailure(code: .permissionDenied, message: "Calendar access denied")
        }
    }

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
