import EventKit
import Foundation

extension CalendarService {
    /// Writes the fields of a create or update request onto an event.
    ///
    /// The rules in `UpdateRules.swift` decide which fields an update keeps.
    func apply(
        _ input: [String: Any], to event: EKEvent, creating: Bool, alarmMutation: [String: Any]?,
        timeMutation: [String: Any]? = nil
    ) throws {
        let (title, calendar) = try titleAndCalendar(input, for: event, creating: creating)
        // An accepted empty title replaces only an empty title, so the event stays untitled.
        if !isBlank(title) {
            event.title = title
        }
        event.calendar = calendar
        let assignTimeZone = try applyTime(
            input, to: event, creating: creating, timeMutation: timeMutation)
        event.location = input["location"] as? String
        event.notes = input["notes"] as? String
        event.url = URL(string: input["url"] as? String ?? "")
        if assignTimeZone {
            applyTimeZone(input, to: event, creating: creating)
        }
        try applyAvailability(input, to: event, calendar: calendar, creating: creating)
        try applyAlarms(input, to: event, creating: creating, alarmMutation: alarmMutation)
        try applyRecurrence(input, to: event, creating: creating)
    }

    /// Gives the title and the writable target calendar, or fails before the event changes.
    private func titleAndCalendar(_ input: [String: Any], for event: EKEvent, creating: Bool)
        throws -> (String, EKCalendar)
    {
        guard let title = input["title"] as? String,
            acceptsTitle(title, existing: creating ? nil : event.title, creating: creating),
            let calendarID = input["calendarId"] as? String,
            let calendar = store.calendar(withIdentifier: calendarID)
        else {
            throw ServiceFailure("invalid", "title and writable calendar are required")
        }
        guard calendar.allowsContentModifications else {
            throw ServiceFailure("invalid", "calendar is read-only")
        }
        let requestedAttendees = input["attendees"] as? [String] ?? []
        if !requestedAttendees.isEmpty {
            throw ServiceFailure(
                "unsupported",
                "Apple's public EventKit API does not permit adding attendees; create the event first and invite attendees in Calendar.app"
            )
        }
        return (title, calendar)
    }

    /// Writes the start and the end, and tells if the zone of the request applies.
    ///
    /// An update without a time mutation is a legacy request with a timed start and end.
    private func applyTime(
        _ input: [String: Any], to event: EKEvent, creating: Bool, timeMutation: [String: Any]?
    ) throws -> Bool {
        if creating {
            guard let time = input["time"] as? [String: Any] else {
                throw ServiceFailure("invalid", "typed event time is required")
            }
            return try applyCreateTime(time, to: event)
        }
        switch timeMutation?["kind"] as? String ?? "replaceLegacy" {
        case "replaceLegacy":
            guard let start = date(input["start"]), let end = date(input["end"]), start < end else {
                throw ServiceFailure("invalid", "valid event start and end are required")
            }
            event.startDate = start
            event.endDate = end
            event.isAllDay = input["allDay"] as? Bool ?? false
            return true
        case "replaceAllDay":
            guard let startText = timeMutation?["startDate"] as? String,
                let endText = timeMutation?["endDateExclusive"] as? String,
                let dates = allDayDates(start: startText, endExclusive: endText)
            else {
                throw ServiceFailure("invalid", "invalid all-day date range")
            }
            event.startDate = dates.0
            event.endDate = dates.1
            event.isAllDay = true
            return false
        case "preserve":
            return false
        default:
            throw ServiceFailure("invalid", "unknown time mutation")
        }
    }

    /// Writes the typed time of a new event, and tells if the zone of the request applies.
    ///
    /// An all-day event stays floating. The zone that `allDayDates` uses only builds the dates,
    /// so the event does not get a zone.
    private func applyCreateTime(_ time: [String: Any], to event: EKEvent) throws -> Bool {
        guard let kind = time["kind"] as? String else {
            throw ServiceFailure("invalid", "event time kind is required")
        }
        switch kind {
        case "timed":
            guard let start = date(time["start"]), let end = date(time["end"]), start < end else {
                throw ServiceFailure("invalid", "valid timed start and end are required")
            }
            event.startDate = start
            event.endDate = end
            event.isAllDay = false
            return true
        case "allDay":
            guard let startText = time["startDate"] as? String,
                let endText = time["endDateExclusive"] as? String,
                let dates = allDayDates(start: startText, endExclusive: endText)
            else {
                throw ServiceFailure(
                    "invalid", "valid all-day start and exclusive end dates are required")
            }
            event.startDate = dates.0
            event.endDate = dates.1
            event.isAllDay = true
            return false
        case "legacyAllDayUnknown":
            throw ServiceFailure("invalid", "legacy all-day create input is not supported")
        default:
            throw ServiceFailure("invalid", "unknown event time kind")
        }
    }

    /// Writes the requested zone, but keeps a floating event floating on an update.
    private func applyTimeZone(_ input: [String: Any], to event: EKEvent, creating: Bool) {
        guard let identifier = input["timeZone"] as? String,
            let timeZone = TimeZone(identifier: identifier),
            creating
                || !keepsFloatingZone(
                    requested: identifier, existing: event.timeZone, machine: TimeZone.current)
        else { return }
        event.timeZone = timeZone
    }

    /// Writes the availability that the calendar supports.
    ///
    /// A new event carries the default value, not a choice of the user, so an unsupported value
    /// does not fail the create.
    private func applyAvailability(
        _ input: [String: Any], to event: EKEvent, calendar: EKCalendar, creating: Bool
    ) throws {
        let requestedAvailability = input["availability"] as? String
        let supported = calendar.supportedEventAvailabilities
        let availability =
            creating
            ? (try? availabilityToWrite(
                requestedAvailability, current: event.availability, supported: supported))
            : try availabilityToWrite(
                requestedAvailability, current: event.availability, supported: supported)
        if let availability {
            event.availability = availability
        }
    }

    /// Writes the alarms of a new event, or of an update with the `replace` intent.
    ///
    /// Other updates keep the stored alarms, also the alarms that agendr cannot edit.
    private func applyAlarms(
        _ input: [String: Any], to event: EKEvent, creating: Bool, alarmMutation: [String: Any]?
    ) throws {
        if creating {
            event.alarms = try replacementAlarms(input["alarms"])
        } else if let alarmMutation {
            guard let kind = alarmMutation["kind"] as? String else {
                throw ServiceFailure("invalidAlarm", "alarm mutation intent is invalid")
            }
            switch kind {
            case "preserve": break
            case "replace": event.alarms = try replacementAlarms(alarmMutation["alarms"])
            default: throw ServiceFailure("invalidAlarm", "unknown alarm mutation intent")
            }
        }
    }

    /// Writes the recurrence rules, but keeps the stored rules when their reduced form is equal.
    private func applyRecurrence(_ input: [String: Any], to event: EKEvent, creating: Bool) throws {
        if let rules = input["recurrence"] as? [[String: Any]] {
            let incoming = try rules.map(recurrenceRule)
            let existing = event.recurrenceRules ?? []
            if creating {
                event.recurrenceRules = incoming
            } else if !sameReducedRules(existing, incoming) {
                event.recurrenceRules = mergedRules(existing, incoming)
            }
        } else if creating {
            event.recurrenceRules = []
        }
    }
}
