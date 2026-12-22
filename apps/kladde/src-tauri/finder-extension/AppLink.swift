import FileProvider
import Foundation

struct LinkError: Error {
    static let unreachable = "unreachable"
    static let notFound = "notFound"
    let code: String
}

enum AppLink {
    static func request(_ body: [String: Any]) throws -> [String: Any] {
        let request = try JSONSerialization.data(withJSONObject: body)
        guard let reply = AppConnection.shared.answer(to: request) else {
            throw LinkError(code: LinkError.unreachable)
        }
        return try checked(reply)
    }

    static func exchangeFolder(_ name: String) throws -> URL {
        guard let group = FinderLink.groupFolder() else {
            throw LinkError(code: LinkError.unreachable)
        }
        return group.appendingPathComponent(name, isDirectory: true)
    }

    private static func checked(_ data: Data) throws -> [String: Any] {
        guard let reply = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw LinkError(code: LinkError.unreachable)
        }
        guard reply["ok"] as? Bool == true else {
            throw LinkError(code: reply["error"] as? String ?? LinkError.unreachable)
        }
        return reply
    }
}

extension LinkError {
    private static let waiting = [LinkError.unreachable, "notReady", "busy", "unavailable"]

    var shown: NSError {
        switch code {
        case LinkError.notFound: return NSFileProviderError(.noSuchItem) as NSError
        case "expired": return NSFileProviderError(.syncAnchorExpired) as NSError
        case "excluded": return NSFileProviderError(.excludedFromSync) as NSError
        case "noRoom": return NSError(domain: NSCocoaErrorDomain, code: NSFileWriteOutOfSpaceError)
        case "tooLarge": return NSError(domain: NSCocoaErrorDomain, code: NSFileReadTooLargeError)
        case let code where LinkError.waiting.contains(code):
            return NSFileProviderError(.serverUnreachable) as NSError
        default: return NSFileProviderError(.cannotSynchronize) as NSError
        }
    }
}

func shownError(_ error: Error) -> NSError {
    (error as? LinkError)?.shown ?? NSFileProviderError(.cannotSynchronize) as NSError
}
