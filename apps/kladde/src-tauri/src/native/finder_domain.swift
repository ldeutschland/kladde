import AppKit
import FileProvider
import Foundation

typealias FinderDone = @convention(c) (UnsafeMutableRawPointer?, Bool) -> Void

private let installFolder = "/Applications/"
private let extensionSettings = "x-apple.systempreferences:com.apple.LoginItems-Settings.extension"

private let disconnectLimit: TimeInterval = 3
private let maxReasonLength = 300

private let finderDomainName = "Drive"
private let finderDomain = NSFileProviderDomain(
    identifier: NSFileProviderDomainIdentifier(FinderLink.domain),
    displayName: finderDomainName
)

@_cdecl("kladde_finder_group_folder")
func finderGroupFolder(_ buffer: UnsafeMutablePointer<UInt8>?, _ capacity: Int) -> Int {
    guard let buffer, let path = FinderLink.groupFolder()?.path else { return 0 }
    let bytes = Array(path.utf8)
    guard bytes.count <= capacity else { return 0 }
    buffer.update(from: bytes, count: bytes.count)
    return bytes.count
}

@_cdecl("kladde_finder_installed")
func finderInstalled() -> Bool {
    Bundle.main.bundlePath.hasPrefix(installFolder)
}

@_cdecl("kladde_finder_peer_trusted")
func finderPeerTrusted(_ socket: Int32) -> Bool {
    guard let own = Bundle.main.bundleIdentifier else { return false }
    return FinderTrust.isTrusted(socket: socket, identifier: own + FinderLink.extensionSuffix)
}

@_cdecl("kladde_finder_set_domain")
func finderSetDomain(_ enabled: Bool, _ context: UnsafeMutableRawPointer?, _ done: FinderDone) {
    if enabled {
        NSFileProviderManager.add(finderDomain) { error in done(context, error == nil) }
    } else {
        NSFileProviderManager.remove(finderDomain, mode: .preserveDirtyUserData) { _, error in
            done(context, error == nil)
        }
    }
}

@_cdecl("kladde_finder_allowed")
func finderAllowed(_ context: UnsafeMutableRawPointer?, _ done: FinderDone) {
    NSFileProviderManager.getDomainsWithCompletionHandler { domains, _ in
        let added = domains.first { $0.identifier == finderDomain.identifier }
        done(context, added?.userEnabled ?? true)
    }
}

@_cdecl("kladde_finder_evict")
func finderEvict(_ item: UnsafePointer<CChar>?, _ context: UnsafeMutableRawPointer?, _ done: FinderDone) {
    guard let item, let manager = NSFileProviderManager(for: finderDomain) else { return done(context, false) }
    manager.evictItem(identifier: NSFileProviderItemIdentifier(String(cString: item))) { error in
        let missing = (error as? NSFileProviderError)?.code == .noSuchItem
        done(context, error == nil || missing)
    }
}

@_cdecl("kladde_finder_open_settings")
func finderOpenSettings() {
    guard let settings = URL(string: extensionSettings) else { return }
    DispatchQueue.main.async { NSWorkspace.shared.open(settings) }
}

@_cdecl("kladde_finder_signal")
func finderSignal() {
    guard let manager = NSFileProviderManager(for: finderDomain) else { return }
    manager.signalErrorResolved(NSFileProviderError(.serverUnreachable)) { _ in }
    manager.signalEnumerator(for: .workingSet) { _ in }
}

@_cdecl("kladde_finder_retry")
func finderRetry() {
    guard let manager = NSFileProviderManager(for: finderDomain) else { return }
    manager.signalErrorResolved(NSFileProviderError(.cannotSynchronize)) { _ in }
}

@_cdecl("kladde_finder_reconnect")
func finderReconnect() {
    NSFileProviderManager.getDomainsWithCompletionHandler { domains, _ in
        let added = domains.first { $0.identifier == finderDomain.identifier }
        guard let added, added.isDisconnected, let manager = NSFileProviderManager(for: added) else { return }
        manager.reconnect { _ in finderSignal() }
    }
}

@_cdecl("kladde_finder_disconnect")
func finderDisconnect(_ reason: UnsafePointer<CChar>?) {
    guard let reason, let manager = NSFileProviderManager(for: finderDomain) else { return }
    let shown = String(String(cString: reason).prefix(maxReasonLength))
    guard !shown.isEmpty else { return }
    let settled = DispatchSemaphore(value: 0)
    manager.disconnect(reason: shown, options: .temporary) { _ in settled.signal() }
    _ = settled.wait(timeout: .now() + disconnectLimit)
}

@_cdecl("kladde_finder_reveal")
func finderReveal() {
    guard let manager = NSFileProviderManager(for: finderDomain) else { return }
    manager.getUserVisibleURL(for: .rootContainer) { url, _ in
        guard let url else { return }
        DispatchQueue.main.async { NSWorkspace.shared.open(url) }
    }
}
