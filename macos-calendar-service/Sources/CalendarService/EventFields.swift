import EventKit
import Foundation

extension CalendarService {
    /// The rules in `UpdateRules.swift` decide which fields an update keeps.
    func apply(
        _ input: [String: Any], to event: EKEvent, creating: Bool, alarmMutation: [String: Any]?,
        timeMutation: [String: Any]? = nil
    ) throws {
        let (title, calendar) = try titleAndCalendar(input, for: event, creating: creating)
        let url = try textToWrite(input["url"] as? String, current: event.url?.absoluteString)
            .map(urlToWrite)
        // An accepted empty title replaces only an empty title, so the event stays untitled.
        if !isBlank(title), title != event.title {
            event.title = title
        }
        event.calendar = calendar
        let assignTimeZone = try applyTime(
            input, to: event, creating: creating, timeMutation: timeMutation)
        if case .some(let location) = textToWrite(
            input["location"] as? String, current: event.location)
        {
            event.location = location
        }
        if case .some(let notes) = textToWrite(input["notes"] as? String, current: event.notes) {
            event.notes = notes
        }
        if case .some(let url) = url {
            event.url = url
        }
        if assignTimeZone {
            applyTimeZone(input, to: event, creating: creating)
        }
        try applyAvailability(input, to: event, calendar: calendar, creating: creating)
        try applyAlarms(input, to: event, creating: creating, alarmMutation: alarmMutation)
        try applyRecurrence(input, to: event, creating: creating)
    }

    /// If the title, target calendar or attendees are invalid, the event stays unchanged.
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

    /// The result tells whether the zone of the request applies.
    ///
    /// An update without a time mutation is a legacy request with a timed start and end.
    func applyTime(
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
            try replaceLegacyTime(input, on: event)
            return true
        case "replaceAllDay":
            guard let startText = timeMutation?["startDate"] as? String,
                let endText = timeMutation?["endDateExclusive"] as? String,
                let dates = allDayDates(start: startText, endExclusive: endText)
            else {
                throw ServiceFailure("invalid", "invalid all-day date range")
            }
            setAllDayDates(dates, on: event)
            return false
        case "preserve":
            return false
        default:
            throw ServiceFailure("invalid", "unknown time mutation")
        }
    }

    /// Writes the start, the end and the all-day flag of a legacy update.
    ///
    /// An all-day event has no zone. When it becomes a timed event, it takes the requested zone,
    /// or the machine zone, so that it does not stay floating.
    func replaceLegacyTime(_ input: [String: Any], on event: EKEvent) throws {
        guard let start = date(input["start"]), let end = date(input["end"]), start < end else {
            throw ServiceFailure("invalid", "valid event start and end are required")
        }
        let allDay = input["allDay"] as? Bool ?? false
        let becomesTimed = event.isAllDay && !allDay
        event.startDate = start
        event.endDate = end
        event.isAllDay = allDay
        if becomesTimed {
            let requested = (input["timeZone"] as? String).flatMap(TimeZone.init(identifier:))
            event.timeZone = requested ?? TimeZone.current
            // The instants are absolute. A new zone must not move them.
            event.startDate = start
            event.endDate = end
        }
    }

    /// Writes floating all-day dates, so that EventKit keeps the requested days.
    ///
    /// On an all-day event, the end setter reads the exclusive end as the last day and adds a
    /// day. On a zoned timed event, the all-day flag moves the dates to the days of the old zone.
    /// A timed, floating event takes the dates without a change.
    private func setAllDayDates(_ dates: (Date, Date), on event: EKEvent) {
        event.isAllDay = false
        event.timeZone = nil
        event.startDate = dates.0
        event.endDate = dates.1
        event.isAllDay = true
    }

    /// The result tells whether the zone of the request applies.
    ///
    /// An all-day event stays floating. The zone that `allDayDates` uses only builds the dates, so
    /// the event does not get a zone.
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
            setAllDayDates(dates, on: event)
            return false
        case "legacyAllDayUnknown":
            throw ServiceFailure("invalid", "legacy all-day create input is not supported")
        default:
            throw ServiceFailure("invalid", "unknown event time kind")
        }
    }

    /// When an update echoes the machine zone, a floating event stays floating.
    private func applyTimeZone(_ input: [String: Any], to event: EKEvent, creating: Bool) {
        guard let identifier = input["timeZone"] as? String,
            let timeZone = TimeZone(identifier: identifier),
            creating
                || !keepsFloatingZone(
                    requested: identifier, existing: event.timeZone, machine: TimeZone.current)
        else { return }
        event.timeZone = timeZone
    }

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

    /// When the reduced recurrence stays equal, the provider details stay unchanged.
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
