import EventKit
import Foundation

extension CalendarService {
    /// Encodes only the reduced rule form that `sameReducedRules` compares.
    func recurrenceJSON(_ rule: EKRecurrenceRule) -> [String: Any] {
        var output: [String: Any] = [
            "frequency": frequencyName(rule.frequency),
            "interval": rule.interval,
            "daysOfWeek": (rule.daysOfTheWeek ?? []).map(dayName),
        ]
        if let end = rule.recurrenceEnd {
            output["occurrenceCount"] = end.occurrenceCount == 0 ? NSNull() : end.occurrenceCount
            output["endDate"] = end.endDate.map(iso.string) ?? NSNull()
        } else {
            output["occurrenceCount"] = NSNull()
            output["endDate"] = NSNull()
        }
        return output
    }

    /// agendr edits only the frequency, the interval, the weekdays and the end.
    ///
    /// When these are equal, the update keeps the existing rules with their month days, positions
    /// and months.
    func sameReducedRules(_ existing: [EKRecurrenceRule], _ incoming: [EKRecurrenceRule])
        -> Bool
    {
        NSArray(array: existing.map(comparedRule)).isEqual(to: incoming.map(comparedRule))
    }

    /// agendr sends the weekdays Monday first, so the compare ignores their order.
    private func comparedRule(_ rule: EKRecurrenceRule) -> [String: Any] {
        recurrenceJSON(rule).merging(["daysOfWeek": weekdaySet(rule)]) { _, set in set }
    }

    /// Gives the weekday names of a rule without their order.
    private func weekdaySet(_ rule: EKRecurrenceRule) -> Set<String> {
        Set((rule.daysOfTheWeek ?? []).map(dayName))
    }

    /// When a rule keeps its frequency and its weekdays, only the interval or the end changed.
    ///
    /// The month days, months, weeks, year days and positions of the existing rule still
    /// apply, and the rule keeps its meaning.
    func mergedRules(_ existing: [EKRecurrenceRule], _ incoming: [EKRecurrenceRule])
        -> [EKRecurrenceRule]
    {
        incoming.enumerated().map { index, new in
            guard index < existing.count else { return new }
            let old = existing[index]
            guard old.frequency == new.frequency, weekdaySet(old) == weekdaySet(new)
            else { return new }
            return EKRecurrenceRule(
                recurrenceWith: new.frequency, interval: new.interval,
                daysOfTheWeek: old.daysOfTheWeek, daysOfTheMonth: old.daysOfTheMonth,
                monthsOfTheYear: old.monthsOfTheYear, weeksOfTheYear: old.weeksOfTheYear,
                daysOfTheYear: old.daysOfTheYear, setPositions: old.setPositions,
                end: new.recurrenceEnd)
        }
    }

    /// A count of zero or less means no count, and an interval below 1 becomes 1.
    func recurrenceRule(_ input: [String: Any]) throws -> EKRecurrenceRule {
        guard let frequencyText = input["frequency"] as? String,
            let frequency = frequency(frequencyText)
        else {
            throw ServiceFailure("invalid", "invalid recurrence frequency")
        }
        let interval = max(1, (input["interval"] as? NSNumber)?.intValue ?? 1)
        let end: EKRecurrenceEnd?
        if let count = input["occurrenceCount"] as? NSNumber, count.intValue > 0 {
            end = EKRecurrenceEnd(occurrenceCount: count.intValue)
        } else if let date = date(input["endDate"]) {
            end = EKRecurrenceEnd(end: date)
        } else {
            end = nil
        }
        let days = (input["daysOfWeek"] as? [String] ?? []).compactMap(recurrenceDay)
        if days.isEmpty {
            return EKRecurrenceRule(recurrenceWith: frequency, interval: interval, end: end)
        }
        return EKRecurrenceRule(
            recurrenceWith: frequency, interval: interval,
            daysOfTheWeek: days, daysOfTheMonth: nil, monthsOfTheYear: nil,
            weeksOfTheYear: nil, daysOfTheYear: nil, setPositions: nil, end: end)
    }

    private func frequencyName(_ frequency: EKRecurrenceFrequency) -> String {
        switch frequency {
        case .daily: return "daily"
        case .weekly: return "weekly"
        case .monthly: return "monthly"
        case .yearly: return "yearly"
        @unknown default: return "weekly"
        }
    }

    private func frequency(_ text: String) -> EKRecurrenceFrequency? {
        switch text.lowercased() {
        case "daily": return .daily
        case "weekly": return .weekly
        case "monthly": return .monthly
        case "yearly": return .yearly
        default: return nil
        }
    }

    private func dayName(_ day: EKRecurrenceDayOfWeek) -> String {
        let names: [EKWeekday: String] = [
            .monday: "MO", .tuesday: "TU", .wednesday: "WE",
            .thursday: "TH", .friday: "FR", .saturday: "SA", .sunday: "SU",
        ]
        let prefix = day.weekNumber == 0 ? "" : String(day.weekNumber)
        return prefix + (names[day.dayOfTheWeek] ?? "MO")
    }

    private func recurrenceDay(_ text: String) -> EKRecurrenceDayOfWeek? {
        let upper = text.uppercased()
        let suffix = String(upper.suffix(2))
        let weekday: EKWeekday
        switch suffix {
        case "MO": weekday = .monday
        case "TU": weekday = .tuesday
        case "WE": weekday = .wednesday
        case "TH": weekday = .thursday
        case "FR": weekday = .friday
        case "SA": weekday = .saturday
        case "SU": weekday = .sunday
        default: return nil
        }
        let number = Int(upper.dropLast(2)) ?? 0
        return EKRecurrenceDayOfWeek(weekday, weekNumber: number)
    }
}
