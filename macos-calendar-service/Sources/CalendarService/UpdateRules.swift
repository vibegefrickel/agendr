import EventKit
import Foundation

// These rules decide which fields an update writes. An update writes only what the user
// changed, so that a save keeps the data that agendr does not show or edit.

/// Tells if a text has only white space.
func isBlank(_ text: String) -> Bool {
    text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
}

/// Tells if a request can store its title.
///
/// EventKit allows an event without a title. A move of that event sends the empty title back,
/// so an update accepts an empty title when the event had no title before.
func acceptsTitle(_ requested: String, existing: String?, creating: Bool) -> Bool {
    !isBlank(requested) || (!creating && isBlank(existing ?? ""))
}

/// Tells if an update keeps a floating event floating.
///
/// The helper reports the machine zone for a floating event, and the draft sends that zone
/// back. An event zone that equals that fallback is not a choice of the user.
func keepsFloatingZone(requested: String, existing: TimeZone?, machine: TimeZone) -> Bool {
    existing == nil && requested == machine.identifier
}

/// Gives the availability to write, or nil to keep the stored value.
///
/// A calendar without availability support reports `notSupported`, and the helper writes no
/// change to it. The helper also skips an unchanged value, because a write of the same value can
/// still change the provider data. A changed value that the calendar does not offer fails, so
/// that the user sees why the value did not change.
func availabilityToWrite(
    _ requested: String?, current: EKEventAvailability,
    supported: EKCalendarEventAvailabilityMask
) throws -> EKEventAvailability? {
    let known: [String: (EKEventAvailability, EKCalendarEventAvailabilityMask)] = [
        "busy": (.busy, .busy),
        "free": (.free, .free),
        "tentative": (.tentative, .tentative),
        "unavailable": (.unavailable, .unavailable),
    ]
    guard let requested, let value = known[requested], value.0 != current, !supported.isEmpty
    else { return nil }
    guard supported.contains(value.1) else {
        throw ServiceFailure(
            "invalid", "this calendar does not support the availability \(requested)")
    }
    return value.0
}
