import FileProvider
import Foundation
import notify

typealias FinderAsk = @convention(c) (UnsafePointer<UInt8>?, Int, UnsafeMutableRawPointer?) -> Void

private let connectingLimit: TimeInterval = 10

private final class FinderReply {
    let send: (Data?) -> Void

    init(_ send: @escaping (Data?) -> Void) {
        self.send = send
    }
}

private final class FinderHost: NSObject, FinderAnswering {
    static let shared = FinderHost()

    private let queue = DispatchQueue(label: "de.kladde.finder.link", qos: .utility)
    private var ask: FinderAsk?
    private var knocks = NOTIFY_TOKEN_INVALID
    private var connection: NSXPCConnection?
    private var connectingSince: Date?

    func open(_ ask: @escaping FinderAsk) {
        queue.async {
            self.ask = ask
            guard self.knocks == NOTIFY_TOKEN_INVALID, let name = FinderLink.knockName() else { return }
            notify_register_dispatch(name, &self.knocks, self.queue) { _ in self.knocked() }
        }
    }

    func close() {
        queue.async {
            self.ask = nil
            if self.knocks != NOTIFY_TOKEN_INVALID { notify_cancel(self.knocks) }
            self.knocks = NOTIFY_TOKEN_INVALID
            self.replace(with: nil)
        }
    }

    func answer(_ request: Data, reply: @escaping (Data?) -> Void) {
        queue.async {
            guard let ask = self.ask else { return reply(nil) }
            let waiting = Unmanaged.passRetained(FinderReply(reply)).toOpaque()
            request.withUnsafeBytes { ask($0.bindMemory(to: UInt8.self).baseAddress, $0.count, waiting) }
        }
    }

    private func knocked() {
        if let connection { greet(over: connection) } else { connect() }
    }

    private func isConnecting() -> Bool {
        connectingSince.map { -$0.timeIntervalSinceNow < connectingLimit } ?? false
    }

    private func connect() {
        guard !isConnecting(), let manager = NSFileProviderManager(for: finderDomain) else { return }
        connectingSince = Date()
        manager.getService(named: NSFileProviderServiceName(FinderLink.service), for: .rootContainer) { service, _ in
            guard let service else { return self.found(nil) }
            service.getFileProviderConnection { connection, _ in self.found(connection) }
        }
    }

    private func found(_ connection: NSXPCConnection?) {
        queue.async {
            self.connectingSince = nil
            if let connection { self.use(connection) }
        }
    }

    private func use(_ connection: NSXPCConnection) {
        guard ask != nil, let own = Bundle.main.bundleIdentifier,
              let wanted = FinderTrust.requirement(for: own + FinderLink.extensionSuffix) else {
            return connection.invalidate()
        }
        connection.setCodeSigningRequirement(wanted)
        connection.exportedInterface = NSXPCInterface(with: FinderAnswering.self)
        connection.exportedObject = self
        connection.remoteObjectInterface = NSXPCInterface(with: FinderGreeting.self)
        connection.invalidationHandler = { [weak connection] in self.lost(connection) }
        connection.resume()
        replace(with: connection)
        greet(over: connection)
    }

    private func greet(over connection: NSXPCConnection) {
        let remote = connection.remoteObjectProxyWithErrorHandler { _ in self.lost(connection) }
        (remote as? FinderGreeting)?.greet {}
    }

    private func lost(_ dead: NSXPCConnection?) {
        queue.async {
            if self.connection === dead { self.replace(with: nil) }
        }
    }

    private func replace(with next: NSXPCConnection?) {
        connection?.invalidate()
        connection = next
    }
}

@_cdecl("kladde_finder_open_link")
func finderOpenLink(_ ask: @escaping FinderAsk) {
    FinderHost.shared.open(ask)
}

@_cdecl("kladde_finder_close_link")
func finderCloseLink() {
    FinderHost.shared.close()
}

@_cdecl("kladde_finder_answer")
func finderAnswer(_ waiting: UnsafeMutableRawPointer?, _ bytes: UnsafePointer<UInt8>?, _ count: Int) {
    guard let waiting else { return }
    let reply = Unmanaged<FinderReply>.fromOpaque(waiting).takeRetainedValue()
    reply.send(bytes.map { Data(bytes: $0, count: count) })
}
