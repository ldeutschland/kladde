import Foundation
import Security
import UIKit

public typealias UploadFinished = @convention(c) (UnsafePointer<CChar>, Int32) -> Void

private let uploadCancelled: Int32 = -1
private let uploadFailed: Int32 = 0
private let sessionSuffix = ".drive-uploads"
private let connectionsPerHost = 2
private let runningWait: TimeInterval = 5

final class BackgroundUploads: NSObject, URLSessionTaskDelegate {
    static let shared = BackgroundUploads()

    private let lock = NSLock()
    private var finished: UploadFinished?
    private var anchor: SecCertificate?
    private var systemDone: (() -> Void)?
    private var opened: URLSession?

    private var session: URLSession {
        lock.lock()
        defer { lock.unlock() }

        if let opened { return opened }
        let name = (Bundle.main.bundleIdentifier ?? "") + sessionSuffix
        let configuration = URLSessionConfiguration.background(withIdentifier: name)

        configuration.sessionSendsLaunchEvents = true
        configuration.isDiscretionary = false
        configuration.httpMaximumConnectionsPerHost = connectionsPerHost
        configuration.httpCookieStorage = nil
        configuration.urlCache = nil
        let made = URLSession(configuration: configuration, delegate: self, delegateQueue: nil)

        opened = made

        return made
    }

    func start(_ finished: UploadFinished, anchor: SecCertificate?) {
        lock.lock()
        self.finished = finished
        self.anchor = anchor
        lock.unlock()
        _ = session
        DispatchQueue.main.async { self.hookDelegate() }
    }

    func add(_ request: URLRequest, body: URL, name: String) {
        try? FileManager.default.setAttributes(
            [.protectionKey: FileProtectionType.completeUntilFirstUserAuthentication],
            ofItemAtPath: body.path
        )
        let task = session.uploadTask(with: request, fromFile: body)

        task.taskDescription = name
        task.resume()
    }

    func cancelAll() {
        let cancelled = DispatchSemaphore(value: 0)

        session.getAllTasks { tasks in
            tasks.forEach { $0.cancel() }
            cancelled.signal()
        }
        _ = cancelled.wait(timeout: .now() + runningWait)
    }

    func running() -> Int32 {
        let counted = DispatchSemaphore(value: 0)
        var count: Int32 = 0

        session.getAllTasks { tasks in
            count = Int32(tasks.filter { $0.state == .running || $0.state == .suspended }.count)
            counted.signal()
        }
        _ = counted.wait(timeout: .now() + runningWait)

        return count
    }

    func systemWaits(_ done: @escaping () -> Void) {
        lock.lock()
        systemDone = done
        lock.unlock()
        _ = session
    }

    private func hookDelegate() {
        guard let delegate = UIApplication.shared.delegate else { return }
        let selector = #selector(
            UIApplicationDelegate.application(_:handleEventsForBackgroundURLSession:completionHandler:))
        let handle: @convention(block) (AnyObject, UIApplication, NSString, @escaping () -> Void) -> Void = {
            _, _, _, done in
            BackgroundUploads.shared.systemWaits(done)
        }

        class_addMethod(
            object_getClass(delegate), selector, imp_implementationWithBlock(handle), "v@:@@@?")
    }

    private func status(of task: URLSessionTask, error: Error?) -> Int32 {
        if let failure = error as NSError? {
            return failure.code == NSURLErrorCancelled ? uploadCancelled : uploadFailed
        }

        guard let answer = task.response as? HTTPURLResponse else { return uploadFailed }

        return Int32(answer.statusCode)
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        lock.lock()
        let report = finished
        lock.unlock()
        guard let report, let name = task.taskDescription else { return }

        name.withCString { report($0, status(of: task, error: error)) }
    }

    func urlSession(
        _ session: URLSession, task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
        completionHandler: @escaping (URLRequest?) -> Void
    ) {
        completionHandler(nil)
    }

    func urlSession(
        _ session: URLSession, task: URLSessionTask, didReceive challenge: URLAuthenticationChallenge,
        completionHandler: @escaping (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    ) {
        lock.lock()
        let anchor = self.anchor
        lock.unlock()
        let space = challenge.protectionSpace

        guard let anchor, space.authenticationMethod == NSURLAuthenticationMethodServerTrust,
            let trust = space.serverTrust
        else {
            completionHandler(.performDefaultHandling, nil)

            return
        }

        SecTrustSetAnchorCertificates(trust, [anchor] as CFArray)
        SecTrustSetAnchorCertificatesOnly(trust, true)

        if SecTrustEvaluateWithError(trust, nil) {
            completionHandler(.useCredential, URLCredential(trust: trust))
        } else {
            completionHandler(.cancelAuthenticationChallenge, nil)
        }
    }

    func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
        lock.lock()
        let done = systemDone

        systemDone = nil
        lock.unlock()
        DispatchQueue.main.async { done?() }
    }
}

private func headerLines(_ text: String) -> [(String, String)] {
    text.split(separator: "\n").compactMap { line -> (String, String)? in
        let fields = line.split(separator: ":", maxSplits: 1)

        guard fields.count == 2 else { return nil }

        return (String(fields[0]), String(fields[1]))
    }
}

@_cdecl("kladde_uploads_start")
public func kladde_uploads_start(_ finished: UploadFinished, _ anchor: UnsafePointer<UInt8>?, _ length: Int) {
    let certificate = anchor.flatMap {
        SecCertificateCreateWithData(nil, Data(bytes: $0, count: length) as CFData)
    }

    BackgroundUploads.shared.start(finished, anchor: certificate)
}

@_cdecl("kladde_uploads_add")
public func kladde_uploads_add(
    _ address: UnsafePointer<CChar>, _ headers: UnsafePointer<CChar>, _ file: UnsafePointer<CChar>,
    _ name: UnsafePointer<CChar>, _ cellular: Bool, _ lowData: Bool
) -> Bool {
    guard let url = URL(string: String(cString: address)), url.scheme == "https" else { return false }
    var request = URLRequest(url: url)

    request.httpMethod = "PUT"
    request.allowsCellularAccess = cellular
    request.allowsExpensiveNetworkAccess = cellular
    request.allowsConstrainedNetworkAccess = lowData

    for (field, value) in headerLines(String(cString: headers)) {
        request.setValue(value, forHTTPHeaderField: field)
    }

    BackgroundUploads.shared.add(
        request, body: URL(fileURLWithPath: String(cString: file)), name: String(cString: name))

    return true
}

@_cdecl("kladde_uploads_cancel")
public func kladde_uploads_cancel() {
    BackgroundUploads.shared.cancelAll()
}

@_cdecl("kladde_uploads_running")
public func kladde_uploads_running() -> Int32 {
    BackgroundUploads.shared.running()
}

@_cdecl("kladde_uploads_in_background")
public func kladde_uploads_in_background() -> Bool {
    if Thread.isMainThread { return UIApplication.shared.applicationState == .background }

    return DispatchQueue.main.sync { UIApplication.shared.applicationState == .background }
}
