import EventKit
import Foundation

#if DEBUG
    extension CalendarService {
        /// Checks the update rules without calendar access, for `agendr-service --self-test`.
        func selfTestFailures() -> [String] {
            var failures: [String] = []
            let checks =
                recurrenceChecks() + mergeChecks() + fieldChecks() + availabilityChecks()
                + requestChecks()
            for (passed, name) in checks where !passed {
                failures.append(name)
            }
            return failures
        }

        private var weekdays: [EKRecurrenceDayOfWeek] {
            [.init(.monday), .init(.tuesday), .init(.wednesday), .init(.thursday), .init(.friday)]
        }

        private var monthDays: EKRecurrenceRule {
            EKRecurrenceRule(
                recurrenceWith: .monthly, interval: 1, daysOfTheWeek: nil,
                daysOfTheMonth: [1, 15], monthsOfTheYear: nil, weeksOfTheYear: nil,
                daysOfTheYear: nil, setPositions: nil, end: nil)
        }

        private var lastWeekday: EKRecurrenceRule {
            EKRecurrenceRule(
                recurrenceWith: .monthly, interval: 1, daysOfTheWeek: weekdays,
                daysOfTheMonth: nil, monthsOfTheYear: nil, weeksOfTheYear: nil,
                daysOfTheYear: nil, setPositions: [-1], end: EKRecurrenceEnd(occurrenceCount: 6))
        }

        /// Gives the rule that agendr sends back after an edit of the reduced fields.
        private func edited(_ rule: EKRecurrenceRule, _ changes: [String: Any]) -> EKRecurrenceRule
        {
            let input = recurrenceJSON(rule).merging(changes) { _, new in new }
            return (try? recurrenceRule(input)) ?? rule
        }

        private func recurrenceChecks() -> [(Bool, String)] {
            let existing = [monthDays, lastWeekday]
            let echoed = existing.map { edited($0, [:]) }
            let changed = [edited(monthDays, ["interval": 2]), lastWeekday]
            return [
                (sameReducedRules(existing, echoed), "unchanged rules keep their details"),
                (!sameReducedRules(existing, changed), "a changed interval replaces the rules"),
                (!sameReducedRules(existing, []), "a removed recurrence replaces the rules"),
            ]
        }

        private func mergeChecks() -> [(Bool, String)] {
            let existing = [monthDays, lastWeekday]
            let merged = mergedRules(
                existing,
                [edited(monthDays, ["interval": 2]), edited(lastWeekday, ["occurrenceCount": 10])])
            let otherFrequency = mergedRules(
                [monthDays], [edited(monthDays, ["frequency": "weekly"])])
            let otherDays = mergedRules(
                [lastWeekday], [edited(lastWeekday, ["daysOfWeek": ["MO"]])])
            return [
                (
                    merged.first?.daysOfTheMonth == [1, 15] && merged.first?.interval == 2,
                    "a changed interval keeps the month days"
                ),
                (
                    merged.last?.setPositions == [-1]
                        && merged.last?.recurrenceEnd?.occurrenceCount == 10,
                    "a changed count keeps the positions"
                ),
                (
                    otherFrequency.first?.daysOfTheMonth == nil
                        && otherFrequency.first?.frequency == .weekly,
                    "a changed frequency drops the month days"
                ),
                (otherDays.first?.setPositions == nil, "changed weekdays drop the positions"),
            ]
        }

        private func fieldChecks() -> [(Bool, String)] {
            let machine = TimeZone(identifier: "Europe/Berlin") ?? .current
            let tokyo = TimeZone(identifier: "Asia/Tokyo")
            return [
                (acceptsTitle("", existing: nil, creating: false), "untitled event can move"),
                (acceptsTitle(" ", existing: "", creating: false), "empty title can move"),
                (!acceptsTitle("", existing: "Probe", creating: false), "title cannot be cleared"),
                (!acceptsTitle("", existing: nil, creating: true), "new event needs a title"),
                (
                    keepsFloatingZone(
                        requested: machine.identifier, existing: nil, machine: machine),
                    "floating event stays floating"
                ),
                (
                    !keepsFloatingZone(requested: "Asia/Tokyo", existing: nil, machine: machine),
                    "floating event takes a chosen zone"
                ),
                (
                    !keepsFloatingZone(
                        requested: machine.identifier, existing: tokyo, machine: machine),
                    "zoned event takes the requested zone"
                ),
            ]
        }

        /// Gives "write" with the raw value, "keep" or "error", so that a check can tell them apart.
        private func availabilityOutcome(
            _ requested: String, _ current: EKEventAvailability,
            _ supported: EKCalendarEventAvailabilityMask
        ) -> String {
            do {
                let value = try availabilityToWrite(
                    requested, current: current, supported: supported)
                return value.map { "write \($0.rawValue)" } ?? "keep"
            } catch {
                return "error"
            }
        }

        private func availabilityChecks() -> [(Bool, String)] {
            let both: EKCalendarEventAvailabilityMask = [.busy, .free]
            let free = "write \(EKEventAvailability.free.rawValue)"
            return [
                (
                    availabilityOutcome("free", .busy, both) == free,
                    "changed availability is written"
                ),
                (availabilityOutcome("busy", .busy, both) == "keep", "unchanged value is kept"),
                (availabilityOutcome("busy", .notSupported, []) == "keep", "no support is silent"),
                (availabilityOutcome("free", .busy, []) == "keep", "no support ignores a change"),
                (
                    availabilityOutcome("notSupported", .busy, both) == "keep",
                    "notSupported is not written as busy"
                ),
                (
                    availabilityOutcome("tentative", .busy, both) == "error",
                    "a changed value outside the mask fails"
                ),
                (
                    availabilityOutcome("tentative", .tentative, both) == "keep",
                    "an unchanged value outside the mask is kept"
                ),
            ]
        }

        /// Gives the error code of a request, or nil for a result.
        private func errorCode(
            _ service: CalendarService, _ method: String, _ params: [String: Any]
        ) -> String? {
            let response = service.handle([
                "protocol": protocolVersion, "id": 1, "method": method, "params": params,
            ])
            return (response["error"] as? [String: Any])?["code"] as? String
        }

        /// Checks requests that fail before they read or write the store.
        private func requestChecks() -> [(Bool, String)] {
            let denied = CalendarService(output: Output(), accessStatus: { .denied })
            let target: [String: Any] = ["calendar": ["calendarId": "self-test-missing"]]
            let calendarMethods: [(String, [String: Any])] = [
                ("calendar.sources", [:]), ("calendar.create", [:]), ("calendar.rename", target),
                ("calendar.setColor", target), ("calendar.delete", target),
            ]
            let occurrence: [String: Any] = [
                "id": "occ-v1:3:e-13:c-11:t20:2026-09-10T08:00:00Z",
                "calendarId": "self-test-missing", "occurrenceStart": "2026-09-10T08:00:00Z",
            ]
            let missing: (String) -> EKCalendar? = { _ in nil }
            let readsAll: ([EKCalendar]?) -> [Bool] = { [$0 == nil] }
            let unknown = eventsInCalendars(["self-test-missing"], lookup: missing, fetch: readsAll)
            let all = eventsInCalendars([], lookup: missing, fetch: readsAll)
            return calendarMethods.map { method, params in
                (
                    errorCode(denied, method, params) == "permission_denied",
                    "\(method) reports a denial as permission_denied"
                )
            } + [
                (
                    errorCode(self, "deleteEvent", occurrence) == "invalid",
                    "an occurrence ID is an invalid mutation target"
                ),
                (unknown.isEmpty, "unknown calendars give no events"),
                (all == [true], "an empty calendar list reads all calendars"),
            ]
        }
    }
#endif
