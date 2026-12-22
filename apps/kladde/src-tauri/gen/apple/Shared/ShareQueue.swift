import CryptoKit
import Foundation
import Security

enum ShareFolder: Int32 {
    case inbox = 0
    case clips = 1
    case drive = 2
    case catalog = 3

    var name: String {
        switch self {
        case .inbox: "Inbox"
        case .clips: "Clips"
        case .drive: "Drive"
        case .catalog: "Catalog"
        }
    }

    var protection: FileProtectionType {
        switch self {
        case .inbox, .clips: .complete
        case .drive, .catalog: .completeUnlessOpen
        }
    }

    func context(_ id: String) -> Data {
        switch self {
        case .inbox: Data(id.utf8)
        case .clips: Data(("clip:" + id).utf8)
        case .drive: Data(("drive:" + id).utf8)
        case .catalog: Data(("catalog:" + id).utf8)
        }
    }
}

enum ShareQueueError: Error {
    case deviceFull
}

private enum DriveShare {
    static let account = "drive"
    static let chunk = 1 << 20
    static let maxBytes: Int64 = 2 << 30
    static let reserve: Int64 = 1 << 30
    static let maxItems = 128
    static let maxName = 255
    static let partial = ".partial"
    static let magic = Data("KLSD".utf8) + [1]
    static let context = Data("kladde-share-drive-v1".utf8)
    static let last: UInt8 = 1
    static let more: UInt8 = 0
}

enum ShareQueue {
    static let limit = 64 * 1024 * 1024
    static let group = "group.de.kladde.notebook.capture"

    static func directory(_ folder: ShareFolder = .inbox) throws -> URL {
        guard let groupURL = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) else {
            throw CocoaError(.fileReadNoPermission)
        }
        var dir = groupURL.appendingPathComponent(folder.name, isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true, attributes: [.protectionKey: folder.protection])
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try dir.setResourceValues(values)
        return dir
    }

    static var largestDriveFile: Int64 { DriveShare.maxBytes }

    static func key(_ account: String = "inbox") throws -> SymmetricKey {
        guard let access = Bundle.main.object(forInfoDictionaryKey: "CaptureKeychainGroup") as? String, !access.isEmpty else {
            throw CocoaError(.fileReadNoPermission)
        }
        let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: group,
            kSecAttrAccount as String: account, kSecAttrAccessGroup as String: access]
        var read = query
        read[kSecReturnData as String] = true
        var result: CFTypeRef?
        let status = SecItemCopyMatching(read as CFDictionary, &result)
        if status == errSecSuccess, let data = result as? Data, data.count == 32 { return SymmetricKey(data: data) }
        guard status == errSecItemNotFound else { throw CocoaError(.fileReadNoPermission) }
        let newKey = SymmetricKey(size: .bits256)
        var insert = query
        insert[kSecValueData as String] = newKey.withUnsafeBytes { Data($0) }
        insert[kSecAttrAccessible as String] = kSecAttrAccessibleWhenUnlockedThisDeviceOnly
        let saved = SecItemAdd(insert as CFDictionary, nil)
        if saved == errSecDuplicateItem {
            guard SecItemCopyMatching(read as CFDictionary, &result) == errSecSuccess,
                  let data = result as? Data, data.count == 32 else { throw CocoaError(.fileReadNoPermission) }
            return SymmetricKey(data: data)
        }
        guard saved == errSecSuccess else { throw CocoaError(.fileWriteNoPermission) }
        return newKey
    }

    static func items(_ folder: ShareFolder = .inbox) throws -> [URL] {
        try FileManager.default.contentsOfDirectory(at: directory(folder), includingPropertiesForKeys: [.creationDateKey], options: [.skipsHiddenFiles])
            .filter { UUID(uuidString: $0.lastPathComponent) != nil }
            .sorted { left, right in
                let first = try left.resourceValues(forKeys: [.creationDateKey]).creationDate ?? .distantPast
                let second = try right.resourceValues(forKeys: [.creationDateKey]).creationDate ?? .distantPast
                return first < second
            }
    }

    static func saveStreamed(source: URL, name: String, type: String, share: [String: Any]? = nil) throws -> UUID {
        let values = try source.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey, .contentModificationDateKey])
        guard values.isRegularFile == true, let size = values.fileSize else { throw CocoaError(.fileReadTooLarge) }
        let input = try FileHandle(forReadingFrom: source)
        defer { try? input.close() }
        let modified = values.contentModificationDate ?? Date()
        let header = try streamHeader(name: name, type: type, size: size, modified: modified, share: share)
        return try enqueue(size: size, header: header) { try input.read(upToCount: $0) ?? Data() }
    }

    static func saveData(_ data: Data, name: String, type: String, share: [String: Any]) throws {
        var offset = 0
        let header = try streamHeader(name: name, type: type, size: data.count, modified: Date(), share: share)
        try enqueue(size: data.count, header: header) { count in
            let end = min(offset + count, data.count)
            defer { offset = end }
            return data.subdata(in: offset..<end)
        }
    }

    private static func streamHeader(name: String, type: String, size: Int, modified: Date,
                                     share: [String: Any]?) throws -> Data {
        var header: [String: Any] = [
            "name": String(name.prefix(DriveShare.maxName)), "type": type, "size": size,
            "modified": Int64(modified.timeIntervalSince1970 * 1000),
        ]
        header["share"] = share
        return try JSONSerialization.data(withJSONObject: header)
    }

    @discardableResult
    private static func enqueue(size: Int, header: Data, read: (Int) throws -> Data) throws -> UUID {
        guard size > 0, Int64(size) <= DriveShare.maxBytes else { throw CocoaError(.fileReadTooLarge) }
        let folder = try directory(.drive)
        guard try items(.drive).count < DriveShare.maxItems else { throw CocoaError(.fileWriteOutOfSpace) }
        let free = try folder.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey])
            .volumeAvailableCapacityForImportantUsage ?? 0
        guard free >= Int64(size) + DriveShare.reserve else { throw ShareQueueError.deviceFull }
        let id = UUID()
        let named = id.uuidString.lowercased()
        let partial = folder.appendingPathComponent(named + DriveShare.partial)
        do {
            try seal(size: size, header: header, id: id, to: partial, read: read)
            try FileManager.default.moveItem(at: partial, to: folder.appendingPathComponent(named))
            return id
        } catch {
            try? FileManager.default.removeItem(at: partial)
            throw error
        }
    }

    private static func seal(size: Int, header: Data, id: UUID, to target: URL, read: (Int) throws -> Data) throws {
        guard FileManager.default.createFile(atPath: target.path, contents: nil,
                                             attributes: [.protectionKey: FileProtectionType.completeUnlessOpen]) else {
            throw CocoaError(.fileWriteUnknown)
        }
        let key = try key(DriveShare.account)
        let output = try FileHandle(forWritingTo: target)
        defer { try? output.close() }
        try output.write(contentsOf: DriveShare.magic)
        try output.write(contentsOf: record(header, index: 0, last: false, id: id, key: key))
        var index: UInt32 = 1
        var written = 0
        while written < size {
            try autoreleasepool {
                let piece = try read(DriveShare.chunk)
                guard !piece.isEmpty, written + piece.count <= size else { throw CocoaError(.fileReadCorruptFile) }
                written += piece.count
                try output.write(contentsOf: record(piece, index: index, last: written == size, id: id, key: key))
                index += 1
            }
        }
        guard try read(1).isEmpty else { throw CocoaError(.fileReadCorruptFile) }
        try output.synchronize()
    }

    private static func record(_ plain: Data, index: UInt32, last: Bool, id: UUID, key: SymmetricKey) throws -> Data {
        let flag = last ? DriveShare.last : DriveShare.more
        var aad = DriveShare.context
        aad.append(contentsOf: withUnsafeBytes(of: id.uuid) { Data($0) })
        aad.append(contentsOf: withUnsafeBytes(of: index.bigEndian) { Data($0) })
        aad.append(flag)
        let box = try ChaChaPoly.seal(plain, using: key, authenticating: aad)
        var out = Data(capacity: plain.count + 33)
        out.append(contentsOf: withUnsafeBytes(of: UInt32(box.ciphertext.count + box.tag.count).bigEndian) { Data($0) })
        out.append(flag)
        out.append(contentsOf: box.nonce)
        out.append(box.ciphertext)
        out.append(box.tag)
        return out
    }

    static func load(_ id: UUID, from folder: ShareFolder = .inbox) throws -> Data {
        let name = id.uuidString.lowercased()
        let file = try directory(folder).appendingPathComponent(name)
        let properties = try file.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey, .isSymbolicLinkKey])
        guard properties.isRegularFile == true, properties.isSymbolicLink != true,
              let size = properties.fileSize, size <= limit + 4096 else { throw CocoaError(.fileReadCorruptFile) }
        return try AES.GCM.open(AES.GCM.SealedBox(combined: Data(contentsOf: file)), using: key(), authenticating: folder.context(name))
    }

    static func remove(_ id: UUID, from folder: ShareFolder = .inbox) throws {
        try FileManager.default.removeItem(at: directory(folder).appendingPathComponent(id.uuidString.lowercased()))
    }
}

enum ShareCatalog {
    private static let account = "catalog"
    private static let fileName = "places"
    private static let context = Data("kladde-share-catalog-v1".utf8)
    private static let maxBytes = 16 * 1024 * 1024

    private static func file() throws -> URL {
        try ShareQueue.directory(.catalog).appendingPathComponent(fileName)
    }

    static func write(_ catalog: Data) throws {
        guard !catalog.isEmpty, catalog.count <= maxBytes,
              let sealed = try AES.GCM.seal(catalog, using: ShareQueue.key(account), authenticating: context).combined else {
            throw CocoaError(.fileWriteUnknown)
        }
        try sealed.write(to: file(), options: [.atomic, .completeFileProtectionUnlessOpen])
    }

    static func read() throws -> Data {
        let source = try file()
        let properties = try source.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey, .isSymbolicLinkKey])
        guard properties.isRegularFile == true, properties.isSymbolicLink != true,
              let size = properties.fileSize, size <= maxBytes + 64 else { throw CocoaError(.fileReadCorruptFile) }
        let sealed = try AES.GCM.SealedBox(combined: Data(contentsOf: source))
        return try AES.GCM.open(sealed, using: ShareQueue.key(account), authenticating: context)
    }
}
