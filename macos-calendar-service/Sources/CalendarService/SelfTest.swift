import EventKit
import Foundation

#if DEBUG
    extension CalendarService {
        /// Runs without calendar access for `agendr-service --self-test`.
        func selfTestFailures() -> [String] {
            let checks =
                recurrenceChecks() + mergeChecks() + fieldChecks() + availabilityChecks()
                + requestChecks() + timedSwitchChecks() + storeChangeChecks()
                + mutationTargetChecks() + allDayWriteChecks() + allDayCalendarChecks()
                + [(Self.requestThread {}.stackSize == 8 << 20, "request thread has 8 MiB stack")]
            return checks.compactMap { passed, name in
                passed ? nil : name
            }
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

        private var sundayWednesday: EKRecurrenceRule {
            EKRecurrenceRule(
                recurrenceWith: .weekly, interval: 1,
                daysOfTheWeek: [.init(.sunday), .init(.wednesday)],
                daysOfTheMonth: nil, monthsOfTheYear: nil, weeksOfTheYear: nil,
                daysOfTheYear: nil, setPositions: nil, end: nil)
        }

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
                (
                    sameReducedRules(
                        [sundayWednesday], [edited(sundayWednesday, ["daysOfWeek": ["WE", "SU"]])]),
                    "the weekday order does not change the rules"
                ),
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
            let reordered = mergedRules(
                [lastWeekday],
                [edited(lastWeekday, ["daysOfWeek": ["FR", "TH", "WE", "TU", "MO"]])])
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
                (reordered.first?.setPositions == [-1], "reordered weekdays keep the positions"),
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
                (textToWrite("", current: nil) == nil, "an empty text keeps a missing text"),
                (textToWrite("Ort", current: "Ort") == nil, "an unchanged text is not written"),
                (textToWrite("Neu", current: "Ort") == .some("Neu"), "a changed text is written"),
                (textToWrite(nil, current: "Ort") == .some(nil), "a removed text is written"),
                (urlOutcome("") == "clear", "an empty URL text clears the URL"),
                (
                    urlOutcome("https://example.com/a") == "https://example.com/a",
                    "a valid URL text is written"
                ),
                (urlOutcome("https://meet example.com/abc") == "error", "a URL with a space fails"),
                (urlOutcome("https://[bad") == "error", "a URL with a broken host fails"),
                (isPlainAlert(.display), "a message alert is editable"),
                (
                    !isPlainAlert(.email) && !isPlainAlert(.audio) && !isPlainAlert(.procedure),
                    "email, sound and script alerts are protected"
                ),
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

        /// Gives the written URL text, "clear" for no URL or "error" for a refused text.
        private func urlOutcome(_ text: String) -> String {
            do {
                return try urlToWrite(text)?.absoluteString ?? "clear"
            } catch {
                return "error"
            }
        }

        /// Gives the zone of an all-day or floating event after a legacy update to `zone`.
        private func zoneAfterTimedUpdate(allDay: Bool, zone: String) -> TimeZone?? {
            let event = EKEvent(eventStore: store)
            event.isAllDay = allDay
            event.timeZone = nil
            let start = Date(timeIntervalSince1970: 1_800_000_000)
            let input: [String: Any] = [
                "start": iso.string(from: start),
                "end": iso.string(from: start.addingTimeInterval(3600)),
                "allDay": false, "timeZone": zone,
            ]
            guard (try? replaceLegacyTime(input, on: event)) != nil, event.startDate == start
            else { return .none }
            return .some(event.timeZone)
        }

        private func timedSwitchChecks() -> [(Bool, String)] {
            [
                (
                    zoneAfterTimedUpdate(allDay: true, zone: "") == .some(TimeZone.current),
                    "all-day event that becomes timed takes the machine zone"
                ),
                (
                    zoneAfterTimedUpdate(allDay: true, zone: "Asia/Tokyo")
                        == .some(TimeZone(identifier: "Asia/Tokyo")),
                    "all-day event that becomes timed takes the requested zone"
                ),
                (
                    zoneAfterTimedUpdate(allDay: false, zone: "") == .some(nil),
                    "floating timed event stays floating"
                ),
            ]
        }

        private func storeChangeChecks() -> [(Bool, String)] {
            resetStoreIfChanged()
            markStoreChanged()
            let first = resetStoreIfChanged()
            let second = resetStoreIfChanged()
            markStoreChanged()
            _ = handle(["protocol": protocolVersion, "id": 1, "method": "authorizationStatus"])
            let afterRequest = resetStoreIfChanged()
            let failing = CalendarService(output: Output(), accessStatus: { .denied })
            _ = failing.handle(["protocol": protocolVersion, "id": 1, "method": "createEvent"])
            let afterFailure = failing.storeResets
            _ = failing.handle([
                "protocol": protocolVersion, "id": 2, "method": "authorizationStatus",
            ])
            return [
                (first, "store change resets the store before the next request"),
                (!second, "store resets once per change"),
                (!afterRequest, "a request resets a changed store"),
                (afterFailure == 1, "a failed request resets the store"),
                (failing.storeResets == afterFailure, "a successful request keeps the store"),
            ]
        }

        private func mutationTargetChecks() -> [(Bool, String)] {
            let start = Date(timeIntervalSince1970: 1_789_000_000.5)
            let sent = iso.date(from: iso.string(from: start)) ?? start
            return [
                (
                    isMutationTarget(
                        providerID: "item", start: start, id: "item", occurrenceStart: sent),
                    "mutation lookup finds a start with a fraction of a second"
                ),
                (
                    !isMutationTarget(
                        providerID: "item", start: start.addingTimeInterval(1), id: "item",
                        occurrenceStart: sent),
                    "mutation lookup refuses a start 1 s away"
                ),
                (
                    !isMutationTarget(
                        providerID: "other", start: start, id: "item", occurrenceStart: sent),
                    "mutation lookup refuses another identifier"
                ),
            ]
        }

        /// Gives the reply dates of `event` after an all-day write of 2027-01-15 to 2027-01-17.
        private func datesAfterAllDayWrite(_ event: EKEvent, creating: Bool) -> AllDayDateRange? {
            let dates: [String: Any] = [
                "startDate": "2027-01-15", "endDateExclusive": "2027-01-17",
            ]
            let written =
                creating
                ? try? applyTime(
                    ["time": dates.merging(["kind": "allDay"]) { old, _ in old }], to: event,
                    creating: true, timeMutation: nil)
                : try? applyTime(
                    [:], to: event, creating: false,
                    timeMutation: dates.merging(["kind": "replaceAllDay"]) { old, _ in old })
            guard written != nil, event.isAllDay else { return nil }
            return normalizedAllDayDateRange(
                start: event.startDate, end: event.endDate, calendar: .current)
        }

        /// Makes an in-memory event from 2027-01-15 09:00 UTC to 10:00 UTC in `zone`.
        private func probeEvent(allDay: Bool, zone: String?) -> EKEvent {
            let event = EKEvent(eventStore: store)
            let start = Date(timeIntervalSince1970: 1_800_003_600)
            event.isAllDay = allDay
            event.timeZone = zone.flatMap(TimeZone.init(identifier:))
            event.startDate = start
            event.endDate = start.addingTimeInterval(3600)
            return event
        }

        private func allDayWriteChecks() -> [(Bool, String)] {
            let expected = AllDayDateRange(startDate: "2027-01-15", endDateExclusive: "2027-01-17")
            let allDay = probeEvent(allDay: true, zone: nil)
            // The write moves the event from other days.
            if let dates = allDayDates(start: "2027-01-20", endExclusive: "2027-01-23") {
                (allDay.startDate, allDay.endDate) = dates
            }
            return [
                (
                    datesAfterAllDayWrite(allDay, creating: false) == expected,
                    "an all-day event moves to the requested dates"
                ),
                (
                    datesAfterAllDayWrite(
                        probeEvent(allDay: false, zone: "Asia/Tokyo"), creating: false)
                        == expected,
                    "a timed event in Tokyo becomes all-day on the requested dates"
                ),
                (
                    datesAfterAllDayWrite(
                        probeEvent(allDay: false, zone: "America/Los_Angeles"), creating: false)
                        == expected,
                    "a timed event in Los Angeles becomes all-day on the requested dates"
                ),
                (
                    datesAfterAllDayWrite(EKEvent(eventStore: store), creating: true) == expected,
                    "a new all-day event takes the requested dates"
                ),
            ]
        }

        /// A user can set another calendar in macOS, but the date text is always Gregorian.
        private func allDayCalendarChecks() -> [(Bool, String)] {
            var buddhist = Calendar(identifier: .buddhist)
            buddhist.timeZone = TimeZone(identifier: "Europe/Berlin") ?? .current
            var gregorian = Calendar(identifier: .gregorian)
            gregorian.timeZone = buddhist.timeZone
            let parsed = allDayDates(
                start: "2026-12-07", endExclusive: "2026-12-08", calendar: buddhist)
            let midnight = gregorian.date(from: DateComponents(year: 2026, month: 12, day: 7))
            let text = midnight.flatMap {
                normalizedAllDayDateRange(
                    start: $0, end: $0.addingTimeInterval(86400), calendar: buddhist)
            }
            return [
                (parsed?.0 == midnight, "a Buddhist calendar parses the date text as Gregorian"),
                (
                    text
                        == AllDayDateRange(startDate: "2026-12-07", endDateExclusive: "2026-12-08"),
                    "a Buddhist calendar writes the date text as Gregorian"
                ),
            ]
        }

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

        private func errorCode(
            _ service: CalendarService, _ method: String, _ params: [String: Any]
        ) -> String? {
            let response = service.handle([
                "protocol": protocolVersion, "id": 1, "method": method, "params": params,
            ])
            return (response["error"] as? [String: Any])?["code"] as? String
        }

        /// Avoids the EventKit store, so that the machine permission cannot affect these tests.
        private func requestChecks() -> [(Bool, String)] {
            let denied = CalendarService(output: Output(), accessStatus: { .denied })
            let granted = CalendarService(output: Output()) {
                if #available(macOS 14.0, *) { return .fullAccess }
                return .authorized
            }
            let target: [String: Any] = ["calendar": ["calendarId": "self-test-missing"]]
            let calendarMethods: [(String, [String: Any])] = [
                ("calendar.sources", [:]), ("calendar.create", [:]), ("calendar.rename", target),
                ("calendar.setColor", target), ("calendar.delete", target),
            ]
            let eventMethods = ["createEvent", "updateEvent", "deleteEvent"]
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
            }
                + eventMethods.map { method in
                    (
                        errorCode(denied, method, [:]) == "permissionDenied",
                        "\(method) reports a denial as permissionDenied"
                    )
                } + [
                    (
                        errorCode(granted, "deleteEvent", occurrence) == "invalid",
                        "an occurrence ID is an invalid mutation target"
                    ),
                    (unknown.isEmpty, "unknown calendars give no events"),
                    (all == [true], "an empty calendar list reads all calendars"),
                ]
        }
    }
#endif
