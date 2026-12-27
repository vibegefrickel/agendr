import EventKit
import Foundation

let protocolVersion = 4

/// The store observer and the request loop write from different threads.
///
/// The lock keeps each line whole.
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

/// The other target files extend this type to answer agendr IPC requests from the EventKit store.
final class CalendarService: @unchecked Sendable {
    let store = EKEventStore()
    private let output: Output
    let iso = ISO8601DateFormatter()
    let fractionalISO = ISO8601DateFormatter()
    /// The self-test replaces it to test a denial without calendar access.
    let accessStatus: () -> EKAuthorizationStatus
    private let storeChangeLock = NSLock()
    /// The observer sets it on the posting thread.
    ///
    /// The request thread resets the store.
    private var storeChanged = false
    /// The self-test reads it to see the reset after a failed request.
    private(set) var storeResets = 0

    /// The store observer makes agendr reload after a change in another app.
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
            self?.markStoreChanged()
            self?.output.write(["protocol": protocolVersion, "notification": "storeChanged"])
        }
    }

    /// A reset on the posting thread can run during a save of a request, so it waits for the
    /// next request.
    func markStoreChanged() {
        storeChangeLock.lock()
        storeChanged = true
        storeChangeLock.unlock()
    }

    /// The result tells whether the store had a change and got a reset.
    @discardableResult
    func resetStoreIfChanged() -> Bool {
        storeChangeLock.lock()
        let changed = storeChanged
        storeChanged = false
        storeChangeLock.unlock()
        if changed {
            resetStore()
        }
        return changed
    }

    /// Drops the unsaved changes of the store, so that the next read gives the saved state.
    func resetStore() {
        store.reset()
        storeResets += 1
    }

    /// Each failure becomes an error response with the ID of the request, so that agendr can match
    /// it to the waiting call.
    func handle(_ request: [String: Any]) -> [String: Any] {
        resetStoreIfChanged()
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
            let result = try execute(method, params: params)
            return ["protocol": protocolVersion, "id": id, "result": result]
        } catch {
            // A failed request can leave changed objects in the store.
            resetStore()
            return failure(id, serviceFailure(error))
        }
    }

    /// Gives the error reply of a failure of any type.
    private func serviceFailure(_ error: Error) -> ServiceFailure {
        switch error {
        case let failure as ServiceFailure: return failure
        case let failure as CalendarFailure:
            return ServiceFailure(failure.code.rawValue, failure.message)
        default: return ServiceFailure("service", error.localizedDescription)
        }
    }

    /// Keeps method failures separate from the response envelope.
    private func execute(_ method: String, params: [String: Any]) throws -> Any {
        switch method {
        case "authorizationStatus": return authorizationStatus()
        case "requestAccess": return try requestAccess()
        case "listCalendars":
            try requireReadAccess()
            return store.calendars(for: .event).map(calendarJSON)
        case "calendar.capabilities":
            return [
                "canListSources": true, "canCreate": true, "canUpdate": true, "canDelete": true,
                "canChangeColor": true,
            ]
        case "calendar.sources": return try calendarSources()
        case "calendar.create": return try createCalendar(params)
        case "calendar.rename": return try renameCalendar(params)
        case "calendar.setColor": return try setCalendarColor(params)
        case "calendar.delete": return try deleteCalendar(params)
        case "fetchEvents": return try fetchEvents(params)
        case "createEvent": return try createEvent(params)
        case "updateEvent": return try updateEvent(params)
        case "deleteEvent": return try deleteEvent(params)
        default: throw ServiceFailure("invalid", "unknown method: \(method)")
        }
    }

    private func failure(_ id: UInt64, _ error: ServiceFailure) -> [String: Any] {
        [
            "protocol": protocolVersion, "id": id,
            "error": ["code": error.code, "message": error.message],
        ]
    }
}

extension CalendarService {
    /// Gives the request thread the 8 MiB stack of the main thread.
    ///
    /// A secondary thread gets only 512 KiB, and a large `fetchEvents` reply can need more.
    static func requestThread(_ body: @escaping @Sendable () -> Void) -> Thread {
        let thread = Thread(block: body)
        thread.stackSize = 8 << 20
        return thread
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
// EventKit posts `EKEventStoreChanged` through the main run loop. A main thread that blocks in
// `readLine` never gets it, so the requests run on their own thread.
CalendarService.requestThread {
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
    exit(0)
}.start()
RunLoop.main.run()
