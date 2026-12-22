import FileProvider
import Foundation
import notify

final class AppConnection: NSObject, NSFileProviderServiceSource, NSXPCListenerDelegate, FinderGreeting {
    static let shared = AppConnection()
    private static let patience: TimeInterval = 5
    private static let knockPause: TimeInterval = 1

    let serviceName = NSFileProviderServiceName(FinderLink.service)
    let isRestricted = true
    private let listener = NSXPCListener.anonymous()
    private let arrival = NSCondition()
    private var app: NSXPCConnection?

    private override init() {
        super.init()
        listener.delegate = self
        listener.resume()
    }

    func makeListenerEndpoint() throws -> NSXPCListenerEndpoint {
        listener.endpoint
    }

    func listener(_ listener: NSXPCListener, shouldAcceptNewConnection connection: NSXPCConnection) -> Bool {
        guard let identifier = Self.appIdentifier(),
              let wanted = FinderTrust.requirement(for: identifier) else { return false }
        connection.setCodeSigningRequirement(wanted)
        connection.exportedInterface = NSXPCInterface(with: FinderGreeting.self)
        connection.exportedObject = self
        connection.remoteObjectInterface = NSXPCInterface(with: FinderAnswering.self)
        connection.invalidationHandler = { [weak self, weak connection] in self?.forget(connection) }
        connection.interruptionHandler = { [weak connection] in connection?.invalidate() }
        connection.resume()
        return true
    }

    func greet(done: @escaping () -> Void) {
        arrival.lock()
        app = NSXPCConnection.current()
        arrival.broadcast()
        arrival.unlock()
        done()
    }

    func answer(to request: Data) -> Data? {
        var received: Data?
        let remote = connected()?.synchronousRemoteObjectProxyWithErrorHandler { _ in } as? FinderAnswering
        remote?.answer(request) { received = $0 }
        return received
    }

    private func connected() -> NSXPCConnection? {
        arrival.lock()
        defer { arrival.unlock() }
        let deadline = Date(timeIntervalSinceNow: Self.patience)
        while app == nil && deadline.timeIntervalSinceNow > 0 {
            Self.knock()
            _ = arrival.wait(until: min(deadline, Date(timeIntervalSinceNow: Self.knockPause)))
        }
        return app
    }

    private func forget(_ connection: NSXPCConnection?) {
        arrival.lock()
        defer { arrival.unlock() }
        if app === connection { app = nil }
    }

    private static func knock() {
        if let name = FinderLink.knockName() { notify_post(name) }
    }

    private static func appIdentifier() -> String? {
        guard let own = Bundle.main.bundleIdentifier, own.hasSuffix(FinderLink.extensionSuffix) else { return nil }
        return String(own.dropLast(FinderLink.extensionSuffix.count))
    }
}
