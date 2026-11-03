import Foundation

/// The calendar dates that a floating all-day event covers.
///
/// The values are calendar dates, not UTC instants. The end date is exclusive.
struct AllDayDateRange: Equatable {
    let startDate: String
    let endDateExclusive: String
}

/// Gives the half-open range of calendar dates for the start and the end of an all-day event.
///
/// EventKit ends an all-day event in two ways. Current macOS releases give 23:59:59 of the last
/// day. Older releases give midnight of the next day. Both become the same exclusive end date.
/// The caller passes the calendar of EventKit. A floating event never goes through UTC before
/// the date extraction, because that conversion can move a date by one day.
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

    let formatter = DateFormatter()
    formatter.calendar = calendar
    formatter.locale = Locale(identifier: "en_US_POSIX")
    formatter.timeZone = calendar.timeZone
    formatter.dateFormat = "yyyy-MM-dd"
    return AllDayDateRange(
        startDate: formatter.string(from: startBoundary),
        endDateExclusive: formatter.string(from: exclusiveBoundary)
    )
}

extension CalendarService {
    /// Parses two `yyyy-MM-dd` dates into the floating start and exclusive end of an event.
    ///
    /// The current calendar builds the dates, so that EventKit shows them on the same days.
    func allDayDates(start: String, endExclusive: String) -> (Date, Date)? {
        let formatter = DateFormatter()
        formatter.calendar = Calendar.current
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = Calendar.current.timeZone
        formatter.dateFormat = "yyyy-MM-dd"
        guard let startDate = formatter.date(from: start),
            let endDate = formatter.date(from: endExclusive), endDate > startDate
        else { return nil }
        return (startDate, endDate)
    }
}
