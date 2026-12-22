import FileProvider
import Foundation
import UniformTypeIdentifiers

private let millisecondsPerSecond = 1000.0
private let privateFolder = 0o700

final class FileProviderExtension: NSObject, NSFileProviderReplicatedExtension, NSFileProviderServicing {
    private let work = DispatchQueue(label: "de.kladde.drive.finder", qos: .utility, attributes: .concurrent)

    required init(domain: NSFileProviderDomain) {
        super.init()
    }

    func invalidate() {}

    private func run(_ task: @escaping () throws -> Void, failed: @escaping (NSError) -> Void) -> Progress {
        let progress = Progress(totalUnitCount: 1)
        work.async {
            do { try task() } catch { failed(shownError(error)) }
            progress.completedUnitCount = 1
        }
        return progress
    }

    private func changed(_ body: [String: Any]) throws -> DriveItem {
        do {
            let reply = try AppLink.request(body)
            guard let item = DriveItem(reply["item"]) else { throw LinkError(code: "failed") }
            return item
        } catch {
            discardHanded(body["file"])
            throw error
        }
    }

    private func discardHanded(_ token: Any?) {
        guard let token = token as? String,
              let incoming = try? AppLink.exchangeFolder(FinderLink.incoming) else { return }
        try? FileManager.default.removeItem(at: incoming.appendingPathComponent(token, isDirectory: true))
    }

    private func handed(_ contents: URL?) throws -> String {
        let token = UUID().uuidString.lowercased()
        let folder = try AppLink.exchangeFolder(FinderLink.incoming).appendingPathComponent(token, isDirectory: true)
        let target = folder.appendingPathComponent(FinderLink.content)
        let manager = FileManager.default
        try manager.createDirectory(at: folder, withIntermediateDirectories: true, attributes: [.posixPermissions: privateFolder])
        do {
            if let contents {
                try manager.copyItem(at: contents, to: target)
            } else if !manager.createFile(atPath: target.path, contents: Data()) {
                throw LinkError(code: "failed")
            }
        } catch {
            try? manager.removeItem(at: folder)
            throw error
        }
        return token
    }

    private func modifiedTime(_ item: NSFileProviderItem) -> Int64 {
        guard let date = item.contentModificationDate ?? nil else { return 0 }
        return max(0, Int64(date.timeIntervalSince1970 * millisecondsPerSecond))
    }

    private func isFolder(_ item: NSFileProviderItem) -> Bool {
        item.contentType?.conforms(to: .directory) ?? false
    }

    private func isLink(_ item: NSFileProviderItem) -> Bool {
        guard let type = item.contentType else { return false }
        return type.conforms(to: .symbolicLink) || type.conforms(to: .aliasFile)
    }

    func item(for identifier: NSFileProviderItemIdentifier, request: NSFileProviderRequest,
              completionHandler: @escaping (NSFileProviderItem?, Error?) -> Void) -> Progress {
        if identifier == .rootContainer {
            completionHandler(RootItem(), nil)
            return Progress()
        }
        return run({
            let reply = try AppLink.request(["op": "item", "id": try place(identifier)])
            guard let item = DriveItem(reply["item"]) else { throw LinkError(code: "notFound") }
            completionHandler(item, nil)
        }, failed: { completionHandler(nil, $0) })
    }

    func fetchContents(for itemIdentifier: NSFileProviderItemIdentifier, version requestedVersion: NSFileProviderItemVersion?,
                       request: NSFileProviderRequest,
                       completionHandler: @escaping (URL?, NSFileProviderItem?, Error?) -> Void) -> Progress {
        run({
            let reply = try AppLink.request(["op": "fetch", "id": try place(itemIdentifier)])
            guard let item = DriveItem(reply["item"]), let token = DriveItem.identifier(reply["file"]) else {
                throw LinkError(code: "failed")
            }
            let file = try AppLink.exchangeFolder(FinderLink.outgoing).appendingPathComponent(token)
            completionHandler(file, item, nil)
        }, failed: { completionHandler(nil, nil, $0) })
    }

    private func created(_ template: NSFileProviderItem, in folder: NSFileProviderItemIdentifier, contents: URL?,
                         merge: Bool) throws -> DriveItem {
        if isLink(template) { throw LinkError(code: "excluded") }
        let parent = try place(folder)
        if isFolder(template) {
            return try changed(["op": "createFolder", "parent": parent, "name": template.filename])
        }
        return try changed([
            "op": "createFile", "parent": parent, "name": template.filename,
            "file": try handed(contents), "modified": modifiedTime(template), "merge": merge,
        ])
    }

    private func existing(_ template: NSFileProviderItem) throws -> DriveItem? {
        let reply = try AppLink.request([
            "op": "find", "parent": try place(template.parentItemIdentifier), "name": template.filename,
        ])
        guard let found = reply["item"], !(found is NSNull) else { return nil }
        guard let item = DriveItem(found) else { throw LinkError(code: "failed") }
        return item
    }

    private func imported(_ template: NSFileProviderItem, contents: URL?, merge: Bool) throws -> DriveItem? {
        let isPlaceholder = merge && contents == nil && !isFolder(template) && !isLink(template)
        if isPlaceholder { return try existing(template) }
        return try created(template, in: template.parentItemIdentifier, contents: contents, merge: merge)
    }

    func createItem(basedOn itemTemplate: NSFileProviderItem, fields: NSFileProviderItemFields, contents url: URL?,
                    options: NSFileProviderCreateItemOptions, request: NSFileProviderRequest,
                    completionHandler: @escaping (NSFileProviderItem?, NSFileProviderItemFields, Bool, Error?) -> Void) -> Progress {
        run({
            let item = try self.imported(itemTemplate, contents: url, merge: options.contains(.mayAlreadyExist))
            completionHandler(item, [], false, nil)
        }, failed: { completionHandler(nil, [], false, $0) })
    }

    private func recreated(_ item: NSFileProviderItem, contents: URL) throws -> DriveItem {
        do {
            return try created(item, in: item.parentItemIdentifier, contents: contents, merge: false)
        } catch let problem as LinkError where problem.code == LinkError.notFound {
            return try created(item, in: .rootContainer, contents: contents, merge: false)
        }
    }

    private func isGone(_ item: NSFileProviderItem) throws -> Bool {
        do {
            _ = try AppLink.request(["op": "item", "id": try place(item.itemIdentifier)])
            return false
        } catch let problem as LinkError where problem.code == LinkError.notFound {
            return true
        }
    }

    private func edited(_ item: NSFileProviderItem, base: NSFileProviderItemVersion, fields: NSFileProviderItemFields,
                        contents: URL?) throws -> DriveItem {
        do {
            return try changed(edit(item, base: base, fields: fields, contents: contents))
        } catch let problem as LinkError where problem.code == LinkError.notFound {
            guard fields.contains(.contents), let contents, item.parentItemIdentifier != .trashContainer,
                  try isGone(item) else { throw problem }
            return try recreated(item, contents: contents)
        }
    }

    private func edit(_ item: NSFileProviderItem, base: NSFileProviderItemVersion, fields: NSFileProviderItemFields,
                      contents: URL?) throws -> [String: Any] {
        let moved = fields.contains(.parentItemIdentifier)
        let trashed = moved && item.parentItemIdentifier == .trashContainer
        var body: [String: Any] = [
            "op": "update", "id": try place(item.itemIdentifier), "moved": moved && !trashed, "trashed": trashed,
            "parent": NSNull(), "modified": modifiedTime(item), "used": fields.contains(.lastUsedDate),
        ]
        if fields.contains(.filename) { body["name"] = item.filename }
        if moved && !trashed { body["parent"] = try place(item.parentItemIdentifier) }
        if fields.contains(.contents), let contents {
            body["file"] = try handed(contents)
            if let seen = DriveItem.revision(of: base) { body["base"] = seen }
        }
        return body
    }

    func modifyItem(_ item: NSFileProviderItem, baseVersion version: NSFileProviderItemVersion,
                    changedFields: NSFileProviderItemFields, contents newContents: URL?,
                    options: NSFileProviderModifyItemOptions, request: NSFileProviderRequest,
                    completionHandler: @escaping (NSFileProviderItem?, NSFileProviderItemFields, Bool, Error?) -> Void) -> Progress {
        run({
            let updated = try self.edited(item, base: version, fields: changedFields, contents: newContents)
            completionHandler(updated, [], false, nil)
        }, failed: { completionHandler(nil, [], false, $0) })
    }

    func deleteItem(identifier: NSFileProviderItemIdentifier, baseVersion version: NSFileProviderItemVersion,
                    options: NSFileProviderDeleteItemOptions, request: NSFileProviderRequest,
                    completionHandler: @escaping (Error?) -> Void) -> Progress {
        run({
            _ = try AppLink.request(["op": "delete", "id": try place(identifier)])
            completionHandler(nil)
        }, failed: { completionHandler($0) })
    }

    func supportedServiceSources(for itemIdentifier: NSFileProviderItemIdentifier,
                                 completionHandler: @escaping ([NSFileProviderServiceSource]?, Error?) -> Void) -> Progress {
        completionHandler(itemIdentifier == .rootContainer ? [AppConnection.shared] : [], nil)
        return Progress()
    }

    func enumerator(for containerItemIdentifier: NSFileProviderItemIdentifier,
                    request: NSFileProviderRequest) throws -> NSFileProviderEnumerator {
        DriveEnumerator(container: containerItemIdentifier, work: work)
    }
}
