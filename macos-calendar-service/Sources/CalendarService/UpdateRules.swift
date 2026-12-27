import EventKit
import Foundation

// An update writes only what the user changed, so that a save keeps the data that agendr does
// not show or edit.

func isBlank(_ text: String) -> Bool {
    text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
}

/// EventKit allows an event without a title.
///
/// If the event had no title before, an update accepts the empty title that a move sends back.
func acceptsTitle(_ requested: String, existing: String?, creating: Bool) -> Bool {
    !isBlank(requested) || (!creating && isBlank(existing ?? ""))
}

/// Gives the text to write, or nil when it equals the current text.
///
/// EventKit reports a missing text as "", so nil and "" are equal. A write of the same location
/// can drop the map data.
func textToWrite(_ requested: String?, current: String?) -> String?? {
    (requested ?? "") == (current ?? "") ? .none : .some(requested)
}

/// Gives the URL of a URL text.
///
/// An empty text clears the URL. A text that Foundation cannot read fails, so that a typing
/// error does not delete the URL.
func urlToWrite(_ text: String?) throws -> URL? {
    guard let text, !text.isEmpty else { return nil }
    guard let url = URL(string: text) else {
        throw ServiceFailure("invalid", "event URL is not valid")
    }
    return url
}

/// Tells if an alarm is a plain message alert.
///
/// An email, sound or script alert keeps its target only when the helper does not write it again.
func isPlainAlert(_ type: EKAlarmType) -> Bool {
    type == .display
}

/// The helper reports the machine zone for a floating event, and the draft sends that zone back.
///
/// An event zone that equals that fallback is not a choice of the user.
func keepsFloatingZone(requested: String, existing: TimeZone?, machine: TimeZone) -> Bool {
    existing == nil && requested == machine.identifier
}

/// A calendar without availability support reports `notSupported`, and the helper writes no
/// change to it.
///
/// The helper also skips an unchanged value, because a write of the same value can still change
/// the provider data. A changed value that the calendar does not offer fails, so that the user
/// sees why the value did not change.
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
