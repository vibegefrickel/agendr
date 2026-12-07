import Foundation

/// Avoids UTC conversion, which can move a floating all-day value to another date.
struct AllDayDateRange: Equatable {
    let startDate: String
    let endDateExclusive: String
}

/// Prevents locale and zone defaults from changing all-day date text.
private func allDayDateFormatter(calendar: Calendar) -> DateFormatter {
    let formatter = DateFormatter()
    // The text is ISO 8601. Another calendar in macOS, such as Buddhist, changes the year.
    formatter.calendar = Calendar(identifier: .gregorian)
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.timeZone = calendar.timeZone
    formatter.dateFormat = "yyyy-MM-dd"
    return formatter
}

/// EventKit ends an all-day event in two ways.
///
/// Current macOS releases give 23:59:59 of the last day. Older releases give midnight of the next
/// day. Both become the same exclusive end date. The caller passes the calendar of EventKit.
/// A floating event never goes through UTC before the date extraction.
func normalizedAllDayDateRange(start: Date, end: Date, calendar: Calendar) -> AllDayDateRange? {
    guard end > start else { return nil }

    let startBoundary = calendar.startOfDay(for: start)
    let endBoundary = calendar.startOfDay(for: end)
    let endTime = calendar.dateComponents([.hour, .minute, .second, .nanosecond], from: end)
    let isMidnight =
        endTime.hour == 0
        && endTime.minute == 0
        && endTime.second == 0
        && (endTime.nanosecond ?? 0) == 0
    guard
        let exclusiveBoundary = isMidnight
            ? Optional(endBoundary)
            : calendar.date(byAdding: .day, value: 1, to: endBoundary),
        exclusiveBoundary > startBoundary
    else {
        return nil
    }

    let formatter = allDayDateFormatter(calendar: calendar)
    return AllDayDateRange(
        startDate: formatter.string(from: startBoundary),
        endDateExclusive: formatter.string(from: exclusiveBoundary)
    )
}

extension CalendarService {
    /// The zone of the current calendar builds the dates, so that EventKit shows them on the same days.
    func allDayDates(start: String, endExclusive: String, calendar: Calendar = .current)
        -> (Date, Date)?
    {
        let formatter = allDayDateFormatter(calendar: calendar)
        guard let startDate = formatter.date(from: start),
            let endDate = formatter.date(from: endExclusive), endDate > startDate
        else { return nil }
        return (startDate, endDate)
    }
}
