import EventKit
import Foundation

let protocolVersion = 2

/// Writes one JSON object per line to stdout.
///
/// The store observer and the request loop write from different threads. The lock keeps each
/// line whole.
final class Output: @unchecked Sendable {
    private let lock = NSLock()

    func write(_ object: [String: Any]) {
        guard JSONSerialization.isValidJSONObject(object),
            let data = try? JSONSerialization.data(withJSONObject: object),
            let line = String(data: data, encoding: .utf8)
        else { return }
        lock.lock()
        FileHandle.standardOutput.write(Data((line + "\n").utf8))
        lock.unlock()
    }
}

/// Answers the IPC requests of agendr from the EventKit store.
///
/// The other files of this target extend the type with the calendar, event and codec parts.
final class CalendarService: @unchecked Sendable {
    let store = EKEventStore()
    private let output: Output
    let iso = ISO8601DateFormatter()
    let fractionalISO = ISO8601DateFormatter()
    /// Reads the calendar permission.
    ///
    /// The self-test replaces it to check a denial without calendar access.
    let accessStatus: () -> EKAuthorizationStatus

    /// Starts to watch the store, so that agendr reloads after a change in another app.
    init(
        output: Output,
        accessStatus: @escaping () -> EKAuthorizationStatus = {
            EKEventStore.authorizationStatus(for: .event)
        }
    ) {
        self.output = output
        self.accessStatus = accessStatus
        fractionalISO.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        NotificationCenter.default.addObserver(
            forName: .EKEventStoreChanged,
            object: store,
            queue: nil
        ) { [weak self] _ in
            self?.store.reset()
            self?.output.write(["protocol": protocolVersion, "notification": "storeChanged"])
        }
    }

    /// Answers one request.
    ///
    /// Each failure becomes an error response with the ID of the request, so that agendr can match
    /// it to the waiting call.
    func handle(_ request: [String: Any]) -> [String: Any] {
        let id = request["id"] as? UInt64 ?? UInt64(request["id"] as? Int ?? 0)
        guard request["protocol"] as? Int == protocolVersion else {
            return failure(
                id, ServiceFailure("protocolMismatch", "expected IPC protocol v\(protocolVersion)"))
        }
        guard let method = request["method"] as? String else {
            return failure(id, ServiceFailure("invalid", "missing method"))
        }
        let params = request["params"] as? [String: Any] ?? [:]
        do {
            let result: Any
            switch method {
            case "authorizationStatus": result = authorizationStatus()
            case "requestAccess": result = try requestAccess()
            case "listCalendars":
                try requireReadAccess()
                result = store.calendars(for: .event).map(calendarJSON)
            case "calendar.capabilities":
                result = [
                    "canListSources": true, "canCreate": true, "canUpdate": true, "canDelete": true,
                    "canChangeColor": true,
                ]
            case "calendar.sources": result = try calendarSources()
            case "calendar.create": result = try createCalendar(params)
            case "calendar.rename": result = try renameCalendar(params)
            case "calendar.setColor": result = try setCalendarColor(params)
            case "calendar.delete": result = try deleteCalendar(params)
            case "fetchEvents": result = try fetchEvents(params)
            case "createEvent": result = try createEvent(params)
            case "updateEvent": result = try updateEvent(params)
            case "deleteEvent": result = try deleteEvent(params)
            case "respondInvitation":
                throw ServiceFailure(
                    "unsupported",
                    "Apple's public EventKit API exposes invitation status as read-only; RSVP in Calendar.app"
                )
            default: throw ServiceFailure("invalid", "unknown method: \(method)")
            }
            return ["protocol": protocolVersion, "id": id, "result": result]
        } catch let error as ServiceFailure {
            return failure(id, error)
        } catch let error as CalendarFailure {
            return failure(id, ServiceFailure(error.code.rawValue, error.message))
        } catch {
            return failure(id, ServiceFailure("service", error.localizedDescription))
        }
    }

    private func failure(_ id: UInt64, _ error: ServiceFailure) -> [String: Any] {
        [
            "protocol": protocolVersion, "id": id,
            "error": ["code": error.code, "message": error.message],
        ]
    }
}

let output = Output()
let service = CalendarService(output: output)
#if DEBUG
    if CommandLine.arguments.dropFirst().first == "--self-test" {
        let failures = service.selfTestFailures()
        for failure in failures {
            print("failed: \(failure)")
        }
        print(failures.isEmpty ? "self-test ok" : "self-test failed")
        exit(failures.isEmpty ? 0 : 1)
    }
#endif
while let line = readLine() {
    guard let data = line.data(using: .utf8),
        let request = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
    else {
        output.write([
            "protocol": protocolVersion, "id": 0,
            "error": ["code": "invalid", "message": "malformed JSON"],
        ])
        continue
    }
    output.write(service.handle(request))
}
