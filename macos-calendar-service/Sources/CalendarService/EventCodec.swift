import EventKit
import Foundation

extension CalendarService {
    /// Parses an ISO 8601 instant with or without fractional seconds.
    func date(_ value: Any?) -> Date? {
        guard let text = value as? String else { return nil }
        return fractionalISO.date(from: text) ?? iso.date(from: text)
    }

    func eventJSON(_ event: EKEvent) -> [String: Any] {
        let attendees = (event.attendees ?? []).map(participantJSON)
        let providerID = event.eventIdentifier ?? event.calendarItemIdentifier
        let allDayDates =
            event.isAllDay
            ? normalizedAllDayDateRange(
                start: event.startDate, end: event.endDate, calendar: Calendar.current)
            : nil
        let start = allDayDates?.startDate ?? iso.string(from: event.startDate)
        var result: [String: Any] = [
            // `providerId` and `seriesId` let the Rust diagnostics tell an occurrence from its
            // series. The mutation lookup does not read them.
            "id": occurrenceID(event, providerID: providerID, start: start),
            "providerId": providerID,
            "seriesId": event.calendarItemIdentifier,
            "calendarId": event.calendar.calendarIdentifier,
            "title": event.title ?? "",
            "start": iso.string(from: event.startDate),
            "end": iso.string(from: event.endDate),
            "allDay": event.isAllDay,
            "location": event.location ?? "",
            "notes": event.notes ?? "",
            "url": event.url?.absoluteString ?? "",
            "timeZone": event.timeZone?.identifier ?? TimeZone.current.identifier,
            "timeZoneProvenance": event.timeZone == nil ? "helperFallback" : "explicitEvent",
            "availability": availabilityName(event.availability),
            "attendees": attendees,
            "alarms": (event.alarms ?? []).map(alarmJSON),
            "recurrence": (event.recurrenceRules ?? []).map(recurrenceJSON),
            "hasRecurrence": event.hasRecurrenceRules,
            "isDetached": event.isDetached,
            "invitationStatus": attendees.first(where: { ($0["isCurrentUser"] as? Bool) == true })?[
                "status"] as? String ?? "unknown",
        ]
        if let dates = allDayDates {
            result["allDayStartDate"] = dates.startDate
            result["allDayEndDateExclusive"] = dates.endDateExclusive
        }
        if let organizer = event.organizer { result["organizer"] = participantJSON(organizer) }
        return result
    }

    /// Gives the key of an event in the app and in the cache.
    ///
    /// Some providers share `eventIdentifier` across the occurrences of a series. The key of a
    /// recurring occurrence adds the calendar, the kind of time and the start. A length prefix on
    /// each part keeps any provider text unambiguous. The UTC start, or the floating all-day date,
    /// keeps the key the same across restarts.
    private func occurrenceID(_ event: EKEvent, providerID: String, start: String) -> String {
        guard event.hasRecurrenceRules else { return providerID }
        let parts = [
            providerID, event.calendar.calendarIdentifier, event.isAllDay ? "d" : "t", start,
        ]
        return "occ-v1:" + parts.map { "\($0.utf8.count):\($0)" }.joined()
    }

    private func participantJSON(_ participant: EKParticipant) -> [String: Any] {
        let address = participant.url.absoluteString
        return [
            "name": participant.name ?? "",
            "email": address.hasPrefix("mailto:") ? String(address.dropFirst(7)) : address,
            "status": participantStatus(participant.participantStatus),
            "isCurrentUser": participant.isCurrentUser,
            "role": participantRole(participant.participantRole),
            "participantType": participantType(participant.participantType),
            // EKParticipant has no public macOS API for the delivery status. The fixed value
            // tells clients that the status is unknown and not editable.
            "scheduleStatus": "unavailable",
        ]
    }

    /// Encodes an alarm and tells if agendr can edit it.
    ///
    /// agendr edits only an alarm without a location or proximity trigger, with an absolute date
    /// or an offset in whole seconds.
    private func alarmJSON(_ alarm: EKAlarm) -> [String: Any] {
        let isAbsolute = alarm.absoluteDate != nil
        let integralOffset = alarm.relativeOffset.rounded() == alarm.relativeOffset
        return [
            "relativeSeconds": alarm.absoluteDate == nil
                ? Int64(alarm.relativeOffset) as Any : NSNull(),
            "absoluteDate": alarm.absoluteDate.map(iso.string) ?? NSNull(),
            "isEditable": alarm.structuredLocation == nil && alarm.proximity == .none
                && (isAbsolute || integralOffset),
        ]
    }

    /// Decodes the alarm list that replaces all alarms of an event.
    func replacementAlarms(_ value: Any?) throws -> [EKAlarm] {
        guard let inputs = value as? [[String: Any]] else {
            throw ServiceFailure("invalidAlarm", "alarm replacement must contain an array")
        }
        return try inputs.map(alarm)
    }

    /// Decodes one alarm, which has a relative offset or an absolute date, never both.
    private func alarm(_ input: [String: Any]) throws -> EKAlarm {
        let absolute = date(input["absoluteDate"])
        let relative = input["relativeSeconds"] as? NSNumber
        switch (absolute, relative) {
        case (let date?, nil): return EKAlarm(absoluteDate: date)
        case (nil, let seconds?): return EKAlarm(relativeOffset: seconds.doubleValue)
        default:
            throw ServiceFailure(
                "invalidAlarm", "alarm must contain exactly one of relativeSeconds or absoluteDate")
        }
    }

    private func participantStatus(_ status: EKParticipantStatus) -> String {
        switch status {
        case .accepted: return "accepted"
        case .declined: return "declined"
        case .tentative: return "tentative"
        case .pending: return "pending"
        case .delegated: return "delegated"
        default: return "unknown"
        }
    }

    private func participantRole(_ role: EKParticipantRole) -> String {
        switch role {
        case .required: return "required"
        case .optional: return "optional"
        case .chair: return "chair"
        case .nonParticipant: return "nonParticipant"
        default: return "unknown"
        }
    }

    private func participantType(_ type: EKParticipantType) -> String {
        switch type {
        case .person: return "person"
        case .room: return "room"
        case .resource: return "resource"
        case .group: return "group"
        default: return "unknown"
        }
    }

    private func availabilityName(_ availability: EKEventAvailability) -> String {
        switch availability {
        case .busy: return "busy"
        case .free: return "free"
        case .tentative: return "tentative"
        case .unavailable: return "unavailable"
        default: return "notSupported"
        }
    }
}
