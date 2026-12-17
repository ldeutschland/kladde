import AppKit
import FileProvider
import Foundation

struct LinkError: Error {
    static let unreachable = "unreachable"
    let code: String
}

enum AppLink {
    private static let extensionSuffixLength = FinderLink.extensionSuffix.count
    private static let launchChecks = 80
    private static let launchCheckPause: TimeInterval = 0.25
    private static let readChunk = 64 * 1024
    private static let lineEnd = UInt8(ascii: "\n")

    static func request(_ body: [String: Any], launching: Bool) throws -> [String: Any] {
        guard let socket = connected(launching: launching) else {
            throw LinkError(code: LinkError.unreachable)
        }
        defer { close(socket) }
        try send(body, over: socket)
        return try checked(reply(from: socket))
    }

    static func exchangeFolder(_ name: String) throws -> URL {
        guard let group = FinderLink.groupFolder() else {
            throw LinkError(code: LinkError.unreachable)
        }
        return group.appendingPathComponent(name, isDirectory: true)
    }

    private static func appIdentifier() -> String? {
        guard let own = Bundle.main.bundleIdentifier, own.hasSuffix(FinderLink.extensionSuffix) else { return nil }
        return String(own.dropLast(extensionSuffixLength))
    }

    private static func address(_ path: String) -> sockaddr_un? {
        var address = sockaddr_un()
        let bytes = Array(path.utf8)
        guard bytes.count < MemoryLayout.size(ofValue: address.sun_path) else { return nil }
        address.sun_family = sa_family_t(AF_UNIX)
        withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: bytes) }
        return address
    }

    private static func opened() -> Int32? {
        guard let path = FinderLink.groupFolder()?.appendingPathComponent(FinderLink.socketName).path,
              var target = address(path), let app = appIdentifier() else { return nil }
        let descriptor = socket(AF_UNIX, SOCK_STREAM, 0)
        guard descriptor >= 0 else { return nil }
        var enabled: Int32 = 1
        setsockopt(descriptor, SOL_SOCKET, SO_NOSIGPIPE, &enabled, socklen_t(MemoryLayout<Int32>.size))
        let size = socklen_t(MemoryLayout<sockaddr_un>.size)
        let result = withUnsafePointer(to: &target) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(descriptor, $0, size) }
        }
        guard result == 0, FinderTrust.isTrusted(socket: descriptor, identifier: app) else {
            close(descriptor)
            return nil
        }
        return descriptor
    }

    private static func connected(launching: Bool) -> Int32? {
        if let socket = opened() { return socket }
        guard launching else { return nil }
        launchApp()
        for _ in 0..<launchChecks {
            Thread.sleep(forTimeInterval: launchCheckPause)
            if let socket = opened() { return socket }
        }
        return nil
    }

    private static func launchApp() {
        let app = Bundle.main.bundleURL
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = false
        configuration.hides = true
        configuration.addsToRecentItems = false
        NSWorkspace.shared.openApplication(at: app, configuration: configuration) { _, _ in }
    }

    private static func send(_ body: [String: Any], over socket: Int32) throws {
        var data = try JSONSerialization.data(withJSONObject: body)
        data.append(lineEnd)
        var sent = 0
        while sent < data.count {
            let written = data.withUnsafeBytes { write(socket, $0.baseAddress! + sent, data.count - sent) }
            guard written > 0 else { throw LinkError(code: LinkError.unreachable) }
            sent += written
        }
    }

    private static func reply(from socket: Int32) throws -> Data {
        var received = Data()
        var chunk = [UInt8](repeating: 0, count: readChunk)
        while !received.contains(lineEnd) {
            let count = read(socket, &chunk, chunk.count)
            guard count > 0 else { throw LinkError(code: LinkError.unreachable) }
            received.append(contentsOf: chunk[0..<count])
        }
        return received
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
        case "notFound": return NSFileProviderError(.noSuchItem) as NSError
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
