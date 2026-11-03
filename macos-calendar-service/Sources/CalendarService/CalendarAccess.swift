import EventKit
import Foundation

/// Carries the error of the permission callback to the waiting request.
final class AccessResult: @unchecked Sendable {
    private let lock = NSLock()
    private var storedError: Error?

    func set(_ error: Error?) {
        lock.lock()
        storedError = error
        lock.unlock()
    }

    func get() -> Error? {
        lock.lock()
        defer { lock.unlock() }
        return storedError
    }
}

extension CalendarService {
    func authorizationStatus() -> String {
        switch EKEventStore.authorizationStatus(for: .event) {
        case .notDetermined: return "notDetermined"
        case .restricted: return "restricted"
        case .denied: return "denied"
        case .fullAccess: return "fullAccess"
        case .writeOnly: return "writeOnly"
        @unknown default: return "notDetermined"
        }
    }

    /// Asks for full calendar access and waits up to 60 seconds for the answer.
    ///
    /// The wait keeps the run loop of this thread running, so that EventKit can deliver the
    /// answer.
    func requestAccess() throws -> String {
        let semaphore = DispatchSemaphore(value: 0)
        let result = AccessResult()
        if #available(macOS 14.0, *) {
            store.requestFullAccessToEvents { _, error in
                result.set(error)
                semaphore.signal()
            }
        } else {
            store.requestAccess(to: .event) { _, error in
                result.set(error)
                semaphore.signal()
            }
        }
        let deadline = Date().addingTimeInterval(60)
        while semaphore.wait(timeout: .now()) == .timedOut {
            if Date() >= deadline {
                throw ServiceFailure("service", "calendar permission request timed out")
            }
            RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.05))
        }
        if let accessError = result.get() { throw accessError }
        return authorizationStatus()
    }

    /// Fails unless the helper has full calendar access.
    ///
    /// Without full access, EventKit returns no events. That empty result looks like an empty
    /// calendar, so the request fails with a clear reason.
    func requireReadAccess() throws {
        let status = EKEventStore.authorizationStatus(for: .event)
        if status == .denied || status == .restricted {
            throw ServiceFailure(
                "permissionDenied",
                "Calendar access is disabled in System Settings → Privacy & Security → Calendars")
        }
        if status == .notDetermined {
            throw ServiceFailure("permissionDenied", "Calendar permission has not been requested")
        }
        if #available(macOS 14.0, *), status == .writeOnly {
            throw ServiceFailure(
                "permissionDenied", "Full Calendar access is required for browsing events")
        }
    }
}
