import CoreGraphics
import EventKit
import Foundation

extension CalendarService {
    func calendarJSON(_ calendar: EKCalendar) -> [String: Any] {
        let defaultIdentifier = store.defaultCalendarForNewEvents?.calendarIdentifier
        return [
            "id": calendar.calendarIdentifier,
            "sourceId": calendar.source.sourceIdentifier,
            "title": calendar.title,
            "account": calendar.source.title,
            "provider": provider(calendar.source.sourceType),
            "color": hex(calendar.cgColor),
            "isWritable": calendar.allowsContentModifications,
            "permissions": calendarPermissions(calendar),
            "enabled": true,
            "isDefault": calendar.calendarIdentifier == defaultIdentifier,
        ]
    }

    /// A writable calendar marks the source writable and is the best sign that the account accepts
    /// a new one.
    func sourceIsWritable(_ source: EKSource) -> Bool {
        store.calendars(for: .event).contains {
            $0.source.sourceIdentifier == source.sourceIdentifier && $0.allowsContentModifications
        }
    }

    /// If a source holds a writable calendar, its encoded form is writable.
    func sourceJSON(_ source: EKSource) -> [String: Any] {
        let writable = sourceIsWritable(source)
        let kind: String
        switch source.sourceType {
        case .local: kind = "local"
        case .exchange: kind = "exchange"
        case .calDAV: kind = "caldav"
        case .mobileMe: kind = "icloud"
        case .subscribed: kind = "subscribed"
        case .birthdays: kind = "birthdays"
        @unknown default: kind = "other"
        }
        return [
            "id": source.sourceIdentifier, "title": source.title, "sourceType": kind,
            "isWritable": writable,
        ]
    }

    /// EventKit has no flag for a deletable calendar.
    ///
    /// An immutable calendar (birthdays) cannot go. For every other calendar, `removeCalendar`
    /// decides, and its rejection becomes `cannot_delete`.
    func supportsCalendarDeletion(_ calendar: EKCalendar) -> Bool {
        !calendar.isImmutable
    }

    func calendarPermissions(_ calendar: EKCalendar) -> [String: Bool] {
        [
            "canCreateEvents": calendar.allowsContentModifications,
            "canModifyEvents": calendar.allowsContentModifications,
            "canModifyMetadata": calendar.allowsContentModifications,
            "canDelete": supportsCalendarDeletion(calendar),
        ]
    }

    /// Parses only `#RRGGBB` text and returns nil for every other form.
    func parseCalendarColor(_ value: String) -> CGColor? {
        guard value.count == 7, value.first == "#", let rgb = Int(value.dropFirst(), radix: 16)
        else { return nil }
        return CGColor(
            red: CGFloat((rgb >> 16) & 0xff) / 255, green: CGFloat((rgb >> 8) & 0xff) / 255,
            blue: CGFloat(rgb & 0xff) / 255, alpha: 1)
    }

    private func provider(_ type: EKSourceType) -> String {
        switch type {
        case .local: return "Local"
        case .exchange: return "Exchange"
        case .calDAV: return "CalDAV"
        case .mobileMe: return "iCloud"
        case .subscribed: return "Subscribed"
        case .birthdays: return "Birthdays"
        @unknown default: return "Unknown"
        }
    }

    /// If the color cannot convert to sRGB, it uses a fixed blue.
    private func hex(_ color: CGColor) -> String {
        guard let sRGB = CGColorSpace(name: CGColorSpace.sRGB),
            let components = color.converted(
                to: sRGB, intent: .defaultIntent, options: nil)?.components
        else {
            return "#5E9EFF"
        }
        let red = Int((components[safe: 0] ?? 0.37) * 255)
        let green = Int((components[safe: 1] ?? 0.62) * 255)
        let blue = Int((components[safe: 2] ?? 1.0) * 255)
        return String(format: "#%02X%02X%02X", red, green, blue)
    }
}

extension Array {
    subscript(safe index: Int) -> Element? { indices.contains(index) ? self[index] : nil }
}
