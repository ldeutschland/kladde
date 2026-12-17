import FileProvider
import Foundation

final class DriveEnumerator: NSObject, NSFileProviderEnumerator {
    private let container: NSFileProviderItemIdentifier
    private let work: DispatchQueue

    init(container: NSFileProviderItemIdentifier, work: DispatchQueue) {
        self.container = container
        self.work = work
    }

    func invalidate() {}

    private func listing(after page: NSFileProviderPage) throws -> [String: Any] {
        let after: Any = DriveItem.identifier(String(data: page.rawValue, encoding: .utf8)) ?? NSNull()
        if container == .workingSet { return ["op": "everything", "after": after] }
        return ["op": "children", "parent": try place(container), "after": after]
    }

    private func nextPage(_ listed: [String: Any]) -> NSFileProviderPage? {
        DriveItem.identifier(listed["next"]).map { NSFileProviderPage(Data($0.utf8)) }
    }

    func enumerateItems(for observer: NSFileProviderEnumerationObserver, startingAt page: NSFileProviderPage) {
        guard container != .trashContainer else { return observer.finishEnumerating(upTo: nil) }
        work.async {
            do {
                let reply = try AppLink.request(self.listing(after: page), launching: false)
                let listed = reply["page"] as? [String: Any] ?? [:]
                observer.didEnumerate(DriveItem.items(listed["items"]))
                observer.finishEnumerating(upTo: self.nextPage(listed))
            } catch {
                observer.finishEnumeratingWithError(shownError(error))
            }
        }
    }

    func enumerateChanges(for observer: NSFileProviderChangeObserver, from anchor: NSFileProviderSyncAnchor) {
        work.async {
            do {
                let known = String(data: anchor.rawValue, encoding: .utf8) ?? ""
                let reply = try AppLink.request(["op": "changes", "anchor": known], launching: false)
                self.report(reply["changes"] as? [String: Any] ?? [:], to: observer)
            } catch {
                observer.finishEnumeratingWithError(shownError(error))
            }
        }
    }

    private func report(_ changes: [String: Any], to observer: NSFileProviderChangeObserver) {
        guard let reached = changes["anchor"] as? String else {
            return observer.finishEnumeratingWithError(NSFileProviderError(.syncAnchorExpired))
        }
        let deleted = (changes["deleted"] as? [Any] ?? []).compactMap { DriveItem.identifier($0) }
        observer.didUpdate(DriveItem.items(changes["updated"]))
        observer.didDeleteItems(withIdentifiers: deleted.map { NSFileProviderItemIdentifier($0) })
        observer.finishEnumeratingChanges(
            upTo: NSFileProviderSyncAnchor(Data(reached.utf8)),
            moreComing: changes["more"] as? Bool ?? false
        )
    }

    func currentSyncAnchor(completionHandler: @escaping (NSFileProviderSyncAnchor?) -> Void) {
        work.async {
            let reply = try? AppLink.request(["op": "anchor"], launching: false)
            let anchor = (reply?["anchor"] as? String).map { NSFileProviderSyncAnchor(Data($0.utf8)) }
            completionHandler(anchor)
        }
    }
}
