import CryptoKit
import Foundation
import Security

enum ShareFolder: Int32 {
    case inbox = 0
    case clips = 1
    case drive = 2

    var name: String {
        switch self {
        case .inbox: "Inbox"
        case .clips: "Clips"
        case .drive: "Drive"
        }
    }

    var protection: FileProtectionType {
        switch self {
        case .inbox, .clips: .complete
        case .drive: .completeUnlessOpen
        }
    }

    func context(_ id: String) -> Data {
        switch self {
        case .inbox: Data(id.utf8)
        case .clips: Data(("clip:" + id).utf8)
        case .drive: Data(("drive:" + id).utf8)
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
    static let maxItems = 64
    static let maxName = 255
    static let partial = ".partial"
    static let magic = Data("KLSD".utf8) + [1]
    static let context = Data("kladde-share-drive-v1".utf8)
    static let last: UInt8 = 1
    static let more: UInt8 = 0
}

enum ShareQueue {
    static let limit = 64 * 1024 * 1024
    static let maxItems = 32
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

    static func save(name: String, type: String, bytes: Data) throws {
        var payload = try JSONSerialization.data(withJSONObject: ["name": String(name.prefix(200)), "type": type])
        payload.append(0)
        payload.append(bytes)
        try store(payload, in: .inbox, size: bytes.count)
    }

    static func saveClip(_ message: Data) throws {
        try store(message, in: .clips, size: message.count)
    }

    private static func store(_ payload: Data, in folder: ShareFolder, size: Int) throws {
        guard size > 0, size <= limit else { throw CocoaError(.fileReadTooLarge) }
        guard try items(folder).count < maxItems else { throw CocoaError(.fileWriteOutOfSpace) }
        let id = UUID().uuidString.lowercased()
        guard let encrypted = try AES.GCM.seal(payload, using: key(), authenticating: folder.context(id)).combined else {
            throw CocoaError(.fileWriteUnknown)
        }
        try encrypted.write(to: directory(folder).appendingPathComponent(id), options: [.atomic, .completeFileProtection])
    }

    static func saveStreamed(source: URL, name: String, type: String) throws {
        let values = try source.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey, .contentModificationDateKey])
        guard values.isRegularFile == true, let size = values.fileSize, size > 0,
              Int64(size) <= DriveShare.maxBytes else { throw CocoaError(.fileReadTooLarge) }
        let folder = try directory(.drive)
        guard try items(.drive).count < DriveShare.maxItems else { throw CocoaError(.fileWriteOutOfSpace) }
        let free = try folder.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey])
            .volumeAvailableCapacityForImportantUsage ?? 0
        guard free >= Int64(size) + DriveShare.reserve else { throw ShareQueueError.deviceFull }
        let id = UUID()
        let named = id.uuidString.lowercased()
        let partial = folder.appendingPathComponent(named + DriveShare.partial)
        let modified = (values.contentModificationDate ?? Date()).timeIntervalSince1970 * 1000
        let header = try JSONSerialization.data(withJSONObject: [
            "name": String(name.prefix(DriveShare.maxName)), "type": type, "size": size, "modified": Int64(modified),
        ])
        do {
            try sealFile(source, size: size, header: header, id: id, to: partial)
            try FileManager.default.moveItem(at: partial, to: folder.appendingPathComponent(named))
        } catch {
            try? FileManager.default.removeItem(at: partial)
            throw error
        }
    }

    private static func sealFile(_ source: URL, size: Int, header: Data, id: UUID, to target: URL) throws {
        guard FileManager.default.createFile(atPath: target.path, contents: nil,
                                             attributes: [.protectionKey: FileProtectionType.completeUnlessOpen]) else {
            throw CocoaError(.fileWriteUnknown)
        }
        let key = try key(DriveShare.account)
        let input = try FileHandle(forReadingFrom: source)
        defer { try? input.close() }
        let output = try FileHandle(forWritingTo: target)
        defer { try? output.close() }
        try output.write(contentsOf: DriveShare.magic)
        try output.write(contentsOf: record(header, index: 0, last: false, id: id, key: key))
        var index: UInt32 = 1
        var written = 0
        while written < size {
            try autoreleasepool {
                let piece = try input.read(upToCount: DriveShare.chunk) ?? Data()
                guard !piece.isEmpty, written + piece.count <= size else { throw CocoaError(.fileReadCorruptFile) }
                written += piece.count
                try output.write(contentsOf: record(piece, index: index, last: written == size, id: id, key: key))
                index += 1
            }
        }
        guard try input.read(upToCount: 1)?.isEmpty ?? true else { throw CocoaError(.fileReadCorruptFile) }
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
