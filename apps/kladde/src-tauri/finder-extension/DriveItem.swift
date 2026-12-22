import FileProvider
import Foundation
import UniformTypeIdentifiers

private let millisecondsPerSecond = 1000.0

final class DriveItem: NSObject, NSFileProviderItem {
    let id: String
    let parent: String?
    let filename: String
    let isFolder: Bool
    let size: Int64
    let modified: Int64
    let revision: String?
    let isKept: Bool
    let isUploaded: Bool
    let inTrash: Bool

    init?(_ json: Any?) {
        guard let fields = json as? [String: Any],
              let id = DriveItem.identifier(fields["id"]),
              let name = fields["name"] as? String, !name.isEmpty,
              let folder = fields["folder"] as? Bool else { return nil }
        self.id = id
        self.parent = DriveItem.identifier(fields["parent"])
        self.filename = name
        self.isFolder = folder
        self.size = (fields["size"] as? NSNumber)?.int64Value ?? 0
        self.modified = (fields["modified"] as? NSNumber)?.int64Value ?? 0
        self.revision = DriveItem.identifier(fields["revision"])
        self.isKept = fields["kept"] as? Bool ?? false
        self.isUploaded = fields["uploaded"] as? Bool ?? true
        self.inTrash = fields["trashed"] as? Bool ?? false
    }

    static func identifier(_ value: Any?) -> String? {
        guard let text = value as? String, let parsed = UUID(uuidString: text) else { return nil }
        return parsed.uuidString.lowercased()
    }

    static func revision(of version: NSFileProviderItemVersion) -> String? {
        identifier(String(data: version.contentVersion, encoding: .utf8))
    }

    static func items(_ json: Any?) -> [DriveItem] {
        (json as? [Any] ?? []).compactMap { DriveItem($0) }
    }

    var itemIdentifier: NSFileProviderItemIdentifier {
        NSFileProviderItemIdentifier(id)
    }

    var parentItemIdentifier: NSFileProviderItemIdentifier {
        if let parent { return NSFileProviderItemIdentifier(parent) }
        return inTrash ? .trashContainer : .rootContainer
    }

    var contentType: UTType {
        if isFolder { return .folder }
        let ending = (filename as NSString).pathExtension
        guard let type = UTType(filenameExtension: ending), !type.conforms(to: .directory) else { return .data }
        return type
    }

    var capabilities: NSFileProviderItemCapabilities {
        if inTrash {
            let trashed: NSFileProviderItemCapabilities = [.allowsReading, .allowsReparenting, .allowsDeleting]
            return isFolder ? trashed.union(.allowsContentEnumerating) : trashed
        }
        let shared: NSFileProviderItemCapabilities = [
            .allowsReading, .allowsRenaming, .allowsReparenting, .allowsDeleting, .allowsTrashing,
        ]
        return isFolder ? shared.union([.allowsAddingSubItems, .allowsContentEnumerating]) : shared.union(.allowsWriting)
    }

    var contentPolicy: NSFileProviderContentPolicy {
        isKept && !inTrash ? .downloadEagerlyAndKeepDownloaded : .downloadLazily
    }

    var isUploading: Bool {
        !isUploaded
    }

    var documentSize: NSNumber? {
        isFolder ? nil : NSNumber(value: size)
    }

    var contentModificationDate: Date? {
        modified > 0 ? Date(timeIntervalSince1970: Double(modified) / millisecondsPerSecond) : nil
    }

    var itemVersion: NSFileProviderItemVersion {
        let content = Data((revision ?? "").utf8)
        let placement = Data("\(parent ?? "")/\(filename)/\(isKept)/\(isUploaded)/\(inTrash)".utf8)
        return NSFileProviderItemVersion(contentVersion: content, metadataVersion: placement)
    }
}

final class RootItem: NSObject, NSFileProviderItem {
    private static let version = Data("root".utf8)

    var itemIdentifier: NSFileProviderItemIdentifier { .rootContainer }
    var parentItemIdentifier: NSFileProviderItemIdentifier { .rootContainer }
    var filename: String { "Drive" }
    var contentType: UTType { .folder }
    var capabilities: NSFileProviderItemCapabilities {
        [.allowsReading, .allowsAddingSubItems, .allowsContentEnumerating]
    }
    var itemVersion: NSFileProviderItemVersion {
        NSFileProviderItemVersion(contentVersion: RootItem.version, metadataVersion: RootItem.version)
    }
}

func place(_ identifier: NSFileProviderItemIdentifier) throws -> Any {
    if identifier == .rootContainer { return NSNull() }
    guard let id = DriveItem.identifier(identifier.rawValue) else { throw LinkError(code: "notFound") }
    return id
}
