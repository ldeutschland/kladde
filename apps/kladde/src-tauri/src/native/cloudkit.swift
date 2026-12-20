import CloudKit
import Foundation
#if os(iOS)
import UIKit
#elseif os(macOS)
import AppKit
#endif

typealias CloudReply = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void
typealias CloudSignal = @convention(c) () -> Void
typealias CloudProgress = @convention(c) (UnsafeMutableRawPointer?, Double) -> Void

private let maxRequestBytes = 64 * 1024 * 1024
private let pageSize = 400
private let incomingFolder = "cloudkit-in"
private let subscriptionID = "kladde-changes"
private let pushGrace: TimeInterval = 10
private let operationLimit: TimeInterval = 600

private struct WireValue: Codable {
    var int: Int64?
    var text: String?
    var bytes: String?
    var asset: String?
}

private struct WireRecord: Codable {
    var name: String
    var kind: String
    var tag: String?
    var fields: [String: WireValue]
}

private struct WireFailure: Codable {
    var kind: String
    var retry: Int?
    var partial: [String: WireFailure]?
}

private struct Request: Decodable {
    var op: String
    var container: String
    var zone: String?
    var names: [String]?
    var keys: [String]?
    var save: [WireRecord]?
    var delete: [String]?
    var atomic: Bool?
    var overwrite: Bool?
    var token: String?
    var longLived: Bool?
    var cellular: Bool?
}

private struct Reply: Encodable {
    var failure: WireFailure?
    var records: [WireRecord?]?
    var changed: [WireRecord]?
    var deleted: [String]?
    var token: String?
    var more: Bool?
    var status: String?
    var zones: [String]?
    var identity: String?
}

private final class Answer {
    private let context: UnsafeMutableRawPointer?
    private let reply: CloudReply
    private let progressed: CloudProgress?
    private let lock = NSLock()
    private var sent = false

    init(_ context: UnsafeMutableRawPointer?, _ reply: CloudReply, _ progressed: CloudProgress?) {
        self.context = context
        self.reply = reply
        self.progressed = progressed
    }

    var watched: Bool { progressed != nil }

    func progress(_ share: Double) {
        lock.lock()
        defer { lock.unlock() }
        guard !sent, let progressed else { return }
        progressed(context, min(max(share, 0), 1))
    }

    func send(_ answer: Reply) {
        lock.lock()
        let first = !sent
        sent = true
        lock.unlock()
        guard first else { return }
        let data = (try? JSONEncoder().encode(answer)) ?? Data()
        data.withUnsafeBytes { raw in
            reply(context, raw.bindMemory(to: UInt8.self).baseAddress, data.count)
        }
    }

    func fail(_ kind: String) {
        send(Reply(failure: WireFailure(kind: kind)))
    }
}

private enum Containers {
    static let lock = NSLock()
    static var known: [String: CKContainer] = [:]

    static func named(_ identifier: String) -> CKContainer {
        lock.lock()
        defer { lock.unlock() }
        if let container = known[identifier] { return container }
        let container = CKContainer(identifier: identifier)
        known[identifier] = container
        return container
    }
}

private func zoneID(_ name: String) -> CKRecordZone.ID {
    CKRecordZone.ID(zoneName: name, ownerName: CKCurrentUserDefaultName)
}

private func failureKind(_ code: CKError.Code) -> String {
    switch code {
    case .serverRecordChanged: return "changed"
    case .unknownItem: return "missing"
    case .zoneNotFound: return "zoneMissing"
    case .userDeletedZone: return "zoneDeleted"
    case .quotaExceeded: return "full"
    case .requestRateLimited, .zoneBusy, .serviceUnavailable, .accountTemporarilyUnavailable: return "busy"
    case .networkUnavailable, .networkFailure, .serverResponseLost, .operationCancelled, .assetFileModified:
        return "network"
    case .notAuthenticated, .managedAccountRestricted: return "account"
    case .limitExceeded: return "limit"
    case .changeTokenExpired: return "expired"
    case .partialFailure: return "partial"
    default: return "refused"
    }
}

private func wireFailure(_ error: Error, partial: [String: WireFailure]? = nil) -> WireFailure {
    guard let cloud = error as? CKError else { return WireFailure(kind: "network") }
    let retry = cloud.retryAfterSeconds.map { Int($0.rounded(.up)) }
    return WireFailure(kind: failureKind(cloud.code), retry: retry, partial: partial)
}

private func itemFailure(_ error: Error) -> WireFailure? {
    guard (error as? CKError)?.code != .batchRequestFailed else { return nil }
    return wireFailure(error)
}

private func systemFields(_ record: CKRecord) -> String {
    let coder = NSKeyedArchiver(requiringSecureCoding: true)
    record.encodeSystemFields(with: coder)
    coder.finishEncoding()
    return coder.encodedData.base64EncodedString()
}

private func restored(_ tag: String) -> CKRecord? {
    guard let data = Data(base64Encoded: tag),
          let coder = try? NSKeyedUnarchiver(forReadingFrom: data) else { return nil }
    coder.requiresSecureCoding = true
    defer { coder.finishDecoding() }
    return CKRecord(coder: coder)
}

private func incomingURL() -> URL? {
    guard let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first else { return nil }
    let folder = caches.appendingPathComponent(incomingFolder, isDirectory: true)
    let attributes: [FileAttributeKey: Any] = [.posixPermissions: 0o700]
    try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true, attributes: attributes)
    return folder.appendingPathComponent(UUID().uuidString)
}

private func keptAsset(_ asset: CKAsset) -> String? {
    guard let source = asset.fileURL, let target = incomingURL() else { return nil }
    guard (try? FileManager.default.copyItem(at: source, to: target)) != nil else { return nil }
    try? FileManager.default.setAttributes([.modificationDate: Date()], ofItemAtPath: target.path)
    return target.path
}

private func wireValue(_ value: Any) -> WireValue? {
    switch value {
    case let asset as CKAsset: return keptAsset(asset).map { WireValue(asset: $0) }
    case let data as Data: return WireValue(bytes: data.base64EncodedString())
    case let text as String: return WireValue(text: text)
    case let number as NSNumber: return WireValue(int: number.int64Value)
    default: return nil
    }
}

private func wireRecord(_ record: CKRecord) -> WireRecord {
    var fields: [String: WireValue] = [:]
    for key in record.allKeys() {
        if let value = record[key], let wire = wireValue(value) { fields[key] = wire }
    }
    let name = record.recordID.recordName
    return WireRecord(name: name, kind: record.recordType, tag: systemFields(record), fields: fields)
}

private func recordValue(_ wire: WireValue) -> CKRecordValue? {
    if let int = wire.int { return NSNumber(value: int) }
    if let text = wire.text { return text as NSString }
    if let bytes = wire.bytes, let data = Data(base64Encoded: bytes) { return data as NSData }
    if let path = wire.asset { return CKAsset(fileURL: URL(fileURLWithPath: path)) }
    return nil
}

private func ckRecord(_ wire: WireRecord, zone: CKRecordZone.ID) -> CKRecord? {
    let id = CKRecord.ID(recordName: wire.name, zoneID: zone)
    let record = wire.tag.flatMap(restored) ?? CKRecord(recordType: wire.kind, recordID: id)
    guard record.recordID == id, record.recordType == wire.kind else { return nil }
    for (key, value) in wire.fields {
        guard let converted = recordValue(value) else { return nil }
        record[key] = converted
    }
    return record
}

private func run(_ operation: CKDatabaseOperation, in database: CKDatabase) {
    operation.qualityOfService = .userInitiated
    operation.configuration.timeoutIntervalForResource = operationLimit
    database.add(operation)
}

private func fetch(_ request: Request, _ database: CKDatabase, _ answer: Answer) {
    guard let zone = request.zone, let names = request.names else { return answer.fail("refused") }
    let ids = names.map { CKRecord.ID(recordName: $0, zoneID: zoneID(zone)) }
    let operation = CKFetchRecordsOperation(recordIDs: ids)
    let lock = NSLock()
    var found: [String: WireRecord] = [:]
    var failure: WireFailure?
    operation.desiredKeys = request.keys
    if answer.watched {
        operation.perRecordProgressBlock = { _, share in answer.progress(share) }
    }
    operation.perRecordResultBlock = { id, result in
        lock.lock()
        defer { lock.unlock() }
        switch result {
        case .success(let record): found[id.recordName] = wireRecord(record)
        case .failure(let error) where (error as? CKError)?.code == .unknownItem: break
        case .failure(let error): failure = failure ?? itemFailure(error)
        }
    }
    operation.fetchRecordsResultBlock = { result in
        lock.lock()
        defer { lock.unlock() }
        if let failure { return answer.send(Reply(failure: failure)) }
        if case .failure(let error) = result, (error as? CKError)?.code != .partialFailure {
            return answer.send(Reply(failure: wireFailure(error)))
        }
        answer.send(Reply(records: names.map { found[$0] }))
    }
    run(operation, in: database)
}

private func modify(_ request: Request, _ database: CKDatabase, _ answer: Answer) {
    guard let name = request.zone else { return answer.fail("refused") }
    let zone = zoneID(name)
    let saves = (request.save ?? []).compactMap { ckRecord($0, zone: zone) }
    guard saves.count == request.save?.count ?? 0 else { return answer.fail("refused") }
    let deletes = (request.delete ?? []).map { CKRecord.ID(recordName: $0, zoneID: zone) }
    let operation = CKModifyRecordsOperation(recordsToSave: saves, recordIDsToDelete: deletes)
    let lock = NSLock()
    var failures: [String: WireFailure] = [:]
    operation.isAtomic = request.atomic ?? false
    operation.savePolicy = request.overwrite == true ? .allKeys : .ifServerRecordUnchanged
    if request.longLived == true {
        operation.configuration.isLongLived = true
        operation.configuration.allowsCellularAccess = request.cellular ?? false
        operation.qualityOfService = .utility
        database.add(operation)
        return answer.send(Reply())
    }
    if answer.watched {
        operation.perRecordProgressBlock = { _, share in answer.progress(share) }
    }
    operation.perRecordSaveBlock = { id, result in
        guard case .failure(let error) = result, let failure = itemFailure(error) else { return }
        lock.lock()
        failures[id.recordName] = failure
        lock.unlock()
    }
    operation.perRecordDeleteBlock = { id, result in
        guard case .failure(let error) = result, let failure = itemFailure(error) else { return }
        lock.lock()
        failures[id.recordName] = failure
        lock.unlock()
    }
    operation.modifyRecordsResultBlock = { result in
        lock.lock()
        defer { lock.unlock() }
        guard case .failure(let error) = result else { return answer.send(Reply()) }
        let partial = (error as? CKError)?.code == .partialFailure
        answer.send(Reply(failure: wireFailure(error, partial: partial ? failures : nil)))
    }
    run(operation, in: database)
}

private func changeToken(_ text: String?) -> CKServerChangeToken? {
    guard let text, let data = Data(base64Encoded: text) else { return nil }
    return try? NSKeyedUnarchiver.unarchivedObject(ofClass: CKServerChangeToken.self, from: data)
}

private func archived(_ token: CKServerChangeToken?) -> String? {
    guard let token else { return nil }
    let data = try? NSKeyedArchiver.archivedData(withRootObject: token, requiringSecureCoding: true)
    return data?.base64EncodedString()
}

private func changes(_ request: Request, _ database: CKDatabase, _ answer: Answer) {
    guard let name = request.zone else { return answer.fail("refused") }
    let zone = zoneID(name)
    let configuration = CKFetchRecordZoneChangesOperation.ZoneConfiguration(
        previousServerChangeToken: changeToken(request.token),
        resultsLimit: pageSize,
        desiredKeys: request.keys
    )
    let operation = CKFetchRecordZoneChangesOperation(
        recordZoneIDs: [zone],
        configurationsByRecordZoneID: [zone: configuration]
    )
    let lock = NSLock()
    var changed: [WireRecord] = []
    var deleted: [String] = []
    var token: String?
    var more = false
    var failure: WireFailure?
    operation.fetchAllChanges = false
    operation.recordWasChangedBlock = { _, result in
        lock.lock()
        defer { lock.unlock() }
        switch result {
        case .success(let record): changed.append(wireRecord(record))
        case .failure(let error): failure = failure ?? itemFailure(error)
        }
    }
    operation.recordWithIDWasDeletedBlock = { id, _ in
        lock.lock()
        deleted.append(id.recordName)
        lock.unlock()
    }
    operation.recordZoneFetchResultBlock = { _, result in
        lock.lock()
        defer { lock.unlock() }
        switch result {
        case .success(let fetched):
            token = archived(fetched.serverChangeToken)
            more = fetched.moreComing
        case .failure(let error):
            failure = failure ?? wireFailure(error)
        }
    }
    operation.fetchRecordZoneChangesResultBlock = { result in
        lock.lock()
        defer { lock.unlock() }
        if let failure { return answer.send(Reply(failure: failure)) }
        if case .failure(let error) = result { return answer.send(Reply(failure: wireFailure(error))) }
        guard let token else { return answer.fail("refused") }
        answer.send(Reply(changed: changed, deleted: deleted, token: token, more: more))
    }
    run(operation, in: database)
}

private func zoneChanges(_ request: Request, _ database: CKDatabase, _ answer: Answer) {
    let operation = CKFetchDatabaseChangesOperation(previousServerChangeToken: changeToken(request.token))
    let lock = NSLock()
    var changed: [String] = []
    var deleted: [String] = []
    let gone: (CKRecordZone.ID) -> Void = { id in
        lock.lock()
        deleted.append(id.zoneName)
        lock.unlock()
    }
    operation.fetchAllChanges = true
    operation.recordZoneWithIDChangedBlock = { id in
        lock.lock()
        changed.append(id.zoneName)
        lock.unlock()
    }
    operation.recordZoneWithIDWasDeletedBlock = gone
    operation.recordZoneWithIDWasPurgedBlock = gone
    operation.recordZoneWithIDWasDeletedDueToUserEncryptedDataResetBlock = gone
    operation.fetchDatabaseChangesResultBlock = { result in
        lock.lock()
        defer { lock.unlock() }
        switch result {
        case .success(let fetched):
            guard let token = archived(fetched.serverChangeToken) else { return answer.fail("refused") }
            answer.send(Reply(deleted: deleted, token: token, zones: changed))
        case .failure(let error):
            answer.send(Reply(failure: wireFailure(error)))
        }
    }
    run(operation, in: database)
}

private func zones(_ request: Request, _ database: CKDatabase, _ answer: Answer, saving: Bool) {
    guard let name = request.zone else { return answer.fail("refused") }
    let zone = zoneID(name)
    let operation = CKModifyRecordZonesOperation(
        recordZonesToSave: saving ? [CKRecordZone(zoneID: zone)] : nil,
        recordZoneIDsToDelete: saving ? nil : [zone]
    )
    operation.modifyRecordZonesResultBlock = { result in
        switch result {
        case .success: answer.send(Reply())
        case .failure(let error): answer.send(Reply(failure: wireFailure(error)))
        }
    }
    run(operation, in: database)
}

private func allZones(_ database: CKDatabase, _ answer: Answer) {
    let operation = CKFetchRecordZonesOperation.fetchAllRecordZonesOperation()
    let lock = NSLock()
    var names: [String] = []
    operation.perRecordZoneResultBlock = { id, result in
        guard case .success = result else { return }
        lock.lock()
        names.append(id.zoneName)
        lock.unlock()
    }
    operation.fetchRecordZonesResultBlock = { result in
        lock.lock()
        defer { lock.unlock() }
        switch result {
        case .success: answer.send(Reply(zones: names.filter { $0 != CKRecordZone.ID.defaultZoneName }))
        case .failure(let error): answer.send(Reply(failure: wireFailure(error)))
        }
    }
    run(operation, in: database)
}

private func statusName(_ status: CKAccountStatus) -> String {
    switch status {
    case .available: return "available"
    case .noAccount: return "noAccount"
    case .restricted: return "restricted"
    case .temporarilyUnavailable: return "temporarilyUnavailable"
    default: return "unknown"
    }
}

private func account(_ container: CKContainer, _ answer: Answer) {
    container.accountStatus { status, error in
        if let error { return answer.send(Reply(failure: wireFailure(error))) }
        answer.send(Reply(status: statusName(status)))
    }
}

private func identity(_ container: CKContainer, _ answer: Answer) {
    container.fetchUserRecordID { id, error in
        if let error { return answer.send(Reply(failure: wireFailure(error))) }
        guard let id else { return answer.fail("account") }
        answer.send(Reply(identity: id.recordName))
    }
}

private func subscribe(_ database: CKDatabase, _ answer: Answer) {
    let subscription = CKDatabaseSubscription(subscriptionID: subscriptionID)
    let notification = CKSubscription.NotificationInfo()
    notification.shouldSendContentAvailable = true
    subscription.notificationInfo = notification
    let operation = CKModifySubscriptionsOperation(subscriptionsToSave: [subscription], subscriptionIDsToDelete: nil)
    operation.modifySubscriptionsResultBlock = { result in
        guard case .failure(let error) = result else { return answer.send(Reply()) }
        answer.send(Reply(failure: wireFailure(error)))
    }
    run(operation, in: database)
}

private enum Signals {
    static let lock = NSLock()
    static var pushed: CloudSignal?
    static var accountChanged: CloudSignal?

    static func keep(pushed: CloudSignal, accountChanged: CloudSignal) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        let first = self.pushed == nil
        self.pushed = pushed
        self.accountChanged = accountChanged
        return first
    }

    static func send(_ pick: () -> CloudSignal?) {
        lock.lock()
        let signal = pick()
        lock.unlock()
        signal?()
    }
}

private func received(_ info: NSDictionary) {
    guard let payload = info as? [AnyHashable: Any],
          let notification = CKNotification(fromRemoteNotificationDictionary: payload),
          notification.subscriptionID == subscriptionID
    else { return }
    Signals.send { Signals.pushed }
}

#if os(iOS)
private func hookPushes() {
    guard let delegate = UIApplication.shared.delegate else { return }
    let selector = #selector(
        UIApplicationDelegate.application(_:didReceiveRemoteNotification:fetchCompletionHandler:))
    let handle: @convention(block) (AnyObject, UIApplication, NSDictionary, @escaping (UIBackgroundFetchResult) -> Void) -> Void = {
        _, _, info, done in
        received(info)
        DispatchQueue.main.asyncAfter(deadline: .now() + pushGrace) { done(.newData) }
    }
    class_addMethod(object_getClass(delegate), selector, imp_implementationWithBlock(handle), "v@:@@@?")
    UIApplication.shared.registerForRemoteNotifications()
}
#elseif os(macOS)
private func hookPushes() {
    guard let delegate = NSApplication.shared.delegate else { return }
    let selector = #selector(NSApplicationDelegate.application(_:didReceiveRemoteNotification:))
    let handle: @convention(block) (AnyObject, NSApplication, NSDictionary) -> Void = { _, _, info in
        received(info)
    }
    class_addMethod(object_getClass(delegate), selector, imp_implementationWithBlock(handle), "v@:@@")
    NSApplication.shared.registerForRemoteNotifications()
}
#endif

private func dispatch(_ request: Request, _ answer: Answer) {
    let container = Containers.named(request.container)
    let database = container.privateCloudDatabase
    switch request.op {
    case "fetch": fetch(request, database, answer)
    case "modify": modify(request, database, answer)
    case "changes": changes(request, database, answer)
    case "createZone": zones(request, database, answer, saving: true)
    case "deleteZone": zones(request, database, answer, saving: false)
    case "account": account(container, answer)
    case "identity": identity(container, answer)
    case "subscribe": subscribe(database, answer)
    case "zones": allZones(database, answer)
    case "zoneChanges": zoneChanges(request, database, answer)
    default: answer.fail("refused")
    }
}

@_cdecl("kladde_cloud_call")
func cloudCall(
    _ request: UnsafePointer<UInt8>?,
    _ length: Int,
    _ context: UnsafeMutableRawPointer?,
    _ reply: CloudReply,
    _ progressed: CloudProgress?
) {
    let answer = Answer(context, reply, progressed)
    guard let request, length > 0, length <= maxRequestBytes else { return answer.fail("refused") }
    let data = Data(bytes: request, count: length)
    guard let decoded = try? JSONDecoder().decode(Request.self, from: data) else { return answer.fail("refused") }
    dispatch(decoded, answer)
}

@_cdecl("kladde_cloud_listen")
func cloudListen(_ pushed: CloudSignal, _ accountChanged: CloudSignal) {
    guard Signals.keep(pushed: pushed, accountChanged: accountChanged) else { return }
    NotificationCenter.default.addObserver(forName: .CKAccountChanged, object: nil, queue: nil) { _ in
        Signals.send { Signals.accountChanged }
    }
    DispatchQueue.main.async { hookPushes() }
}

@_cdecl("kladde_cloud_sweep")
func cloudSweep(_ olderThan: Double) {
    guard let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first else { return }
    let folder = caches.appendingPathComponent(incomingFolder, isDirectory: true)
    guard olderThan > 0 else {
        try? FileManager.default.removeItem(at: folder)
        return
    }
    let cutoff = Date().addingTimeInterval(-olderThan)
    let keys: [URLResourceKey] = [.contentModificationDateKey]
    let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: keys)) ?? []
    for file in files {
        let modified = (try? file.resourceValues(forKeys: Set(keys)))?.contentModificationDate ?? .distantPast
        if modified < cutoff { try? FileManager.default.removeItem(at: file) }
    }
}
