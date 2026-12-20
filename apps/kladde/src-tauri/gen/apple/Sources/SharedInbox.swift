import Foundation

@_cdecl("kladde_share_read")
func shareRead(_ folder: Int32, _ name: UnsafePointer<CChar>, _ output: UnsafeMutableRawPointer,
               _ copy: @convention(c) (UnsafeMutableRawPointer, UnsafePointer<UInt8>?, Int) -> Void) -> Bool {
    guard let place = ShareFolder(rawValue: folder), place != .catalog else { return false }
    do {
        let id = String(cString: name)
        let data: Data
        if id.isEmpty {
            data = try JSONEncoder().encode(ShareQueue.items(place).map { $0.lastPathComponent })
        } else if let uuid = UUID(uuidString: id) {
            data = try ShareQueue.load(uuid, from: place)
        } else { return false }
        data.withUnsafeBytes { copy(output, $0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
        return true
    } catch { return false }
}

@_cdecl("kladde_share_remove")
func shareRemove(_ folder: Int32, _ name: UnsafePointer<CChar>) -> Bool {
    guard let place = ShareFolder(rawValue: folder), place != .catalog,
          let uuid = UUID(uuidString: String(cString: name)) else { return false }
    do {
        try ShareQueue.remove(uuid, from: place)
        return true
    } catch CocoaError.fileNoSuchFile {
        return true
    } catch { return false }
}

@_cdecl("kladde_share_drive_folder")
func shareDriveFolder(_ output: UnsafeMutableRawPointer,
                      _ copy: @convention(c) (UnsafeMutableRawPointer, UnsafePointer<UInt8>?, Int) -> Void) -> Bool {
    guard let path = try? ShareQueue.directory(.drive).path else { return false }
    let bytes = Data(path.utf8)
    bytes.withUnsafeBytes { copy(output, $0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
    return true
}

@_cdecl("kladde_share_drive_key")
func shareDriveKey(_ output: UnsafeMutablePointer<UInt8>, _ capacity: Int) -> Bool {
    guard capacity == 32, let key = try? ShareQueue.key("drive") else { return false }
    return key.withUnsafeBytes { bytes in
        guard bytes.count == capacity, let base = bytes.baseAddress else { return false }
        output.update(from: base.assumingMemoryBound(to: UInt8.self), count: capacity)
        return true
    }
}

@_cdecl("kladde_share_catalog_write")
func shareCatalogWrite(_ bytes: UnsafePointer<UInt8>?, _ length: Int) -> Bool {
    guard let bytes, length > 0 else { return false }
    do {
        try ShareCatalog.write(Data(bytes: bytes, count: length))
        return true
    } catch { return false }
}
