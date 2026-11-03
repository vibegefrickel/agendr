/// The error codes of the calendar requests in protocol v2.
///
/// The Rust side matches these raw values. They are not localized, and they never show an
/// NSError domain.
enum CalendarErrorCode: String {
    case notFound = "not_found"
    case permissionDenied = "permission_denied"
    case readOnly = "read_only"
    case cannotModifyMetadata = "cannot_modify_metadata"
    case cannotDelete = "cannot_delete"
    case sourceNotFound = "source_not_found"
    case sourceUnavailable = "source_unavailable"
    case unsupported = "unsupported"
    case invalidTitle = "invalid_title"
    case invalidColor = "invalid_color"
    case internalError = "internal"
}

/// A failed calendar request with a code from the wire contract.
struct CalendarFailure: Error {
    let code: CalendarErrorCode
    let message: String
}

/// A failed request with the code and the message that agendr shows.
struct ServiceFailure: Error {
    let code: String
    let message: String

    init(_ code: String, _ message: String) {
        self.code = code
        self.message = message
    }
}
