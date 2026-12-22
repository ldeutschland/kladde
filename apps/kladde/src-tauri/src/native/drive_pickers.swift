import PhotosUI
import UIKit
import UniformTypeIdentifiers
import VisionKit

public typealias PickedFiles = @convention(c) (UnsafePointer<CChar>) -> Void

private let missedFile = ""

private enum PickLimits {
    static let photos = 100
    static let privateFolder: Int16 = 0o700
    static let privateFile: Int16 = 0o600
    static let scanName = "d.M.yyyy HH.mm"
    static let fallbackName = "Datei"
    static let pathSeparator = "/"
}

private func cleanedName(_ name: String) -> String {
    let plain = name
        .replacingOccurrences(of: PickLimits.pathSeparator, with: "-")
        .trimmingCharacters(in: .whitespacesAndNewlines)
    return plain.isEmpty || plain.hasPrefix(".") ? PickLimits.fallbackName + plain : plain
}

private func privatePlace(for name: String, in folder: URL) -> URL? {
    let place = folder.appendingPathComponent(UUID().uuidString, isDirectory: true)
    do {
        try FileManager.default.createDirectory(
            at: place,
            withIntermediateDirectories: false,
            attributes: [.posixPermissions: PickLimits.privateFolder]
        )
        return place.appendingPathComponent(cleanedName(name))
    } catch {
        return nil
    }
}

private func sealed(_ target: URL) -> String? {
    do {
        try FileManager.default.setAttributes([.posixPermissions: PickLimits.privateFile], ofItemAtPath: target.path)
        return target.path
    } catch {
        try? FileManager.default.removeItem(at: target.deletingLastPathComponent())
        return nil
    }
}

private func keptCopy(of source: URL, named name: String, in folder: URL) -> String? {
    guard let target = privatePlace(for: name, in: folder) else { return nil }
    do {
        try FileManager.default.copyItem(at: source, to: target)
        return sealed(target)
    } catch {
        try? FileManager.default.removeItem(at: target.deletingLastPathComponent())
        return nil
    }
}

private func report(_ paths: [String], to done: PickedFiles) {
    let data = (try? JSONEncoder().encode(paths)) ?? Data("[]".utf8)
    String(decoding: data, as: UTF8.self).withCString { done($0) }
}

private func scanName() -> String {
    let format = DateFormatter()
    format.dateFormat = PickLimits.scanName
    return "Scan " + format.string(from: Date()) + ".pdf"
}

private final class Collected: @unchecked Sendable {
    private let lock = NSLock()
    private var paths: [String] = []

    func add(_ path: String) {
        lock.lock()
        paths.append(path)
        lock.unlock()
    }

    var all: [String] {
        lock.lock()
        defer { lock.unlock() }
        return paths
    }
}

@MainActor
private final class DrivePickers: NSObject {
    static let shared = DrivePickers()
    private var done: PickedFiles?
    private var folder: URL?
    private var stage: UIWindow?

    private var scene: UIWindowScene? {
        UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
    }

    func show(_ sheet: UIViewController, into folder: URL, _ done: @escaping PickedFiles) {
        guard stage == nil, let scene else {
            report([], to: done)
            return
        }
        self.done = done
        self.folder = folder
        let window = UIWindow(windowScene: scene)
        window.rootViewController = UIViewController()
        window.isHidden = false
        stage = window
        sheet.presentationController?.delegate = self
        window.rootViewController?.present(sheet, animated: true)
    }

    func photos(into folder: URL, _ done: @escaping PickedFiles) {
        var configuration = PHPickerConfiguration()
        configuration.selectionLimit = PickLimits.photos
        configuration.filter = .any(of: [.images, .videos])
        configuration.preferredAssetRepresentationMode = .current
        let picker = PHPickerViewController(configuration: configuration)
        picker.delegate = self
        show(picker, into: folder, done)
    }

    func documents(into folder: URL, _ done: @escaping PickedFiles) {
        let picker = UIDocumentPickerViewController(forOpeningContentTypes: [.item], asCopy: true)
        picker.allowsMultipleSelection = true
        picker.delegate = self
        show(picker, into: folder, done)
    }

    func scan(into folder: URL, _ done: @escaping PickedFiles) {
        guard VNDocumentCameraViewController.isSupported else {
            report([], to: done)
            return
        }
        let camera = VNDocumentCameraViewController()
        camera.delegate = self
        show(camera, into: folder, done)
    }

    func close() -> (PickedFiles, URL)? {
        guard let done, let folder else { return nil }
        self.done = nil
        self.folder = nil
        stage?.rootViewController?.dismiss(animated: true)
        stage?.isHidden = true
        stage = nil
        return (done, folder)
    }

    func finish(_ paths: [String]) {
        guard let (done, _) = close() else { return }
        report(paths, to: done)
    }
}

extension DrivePickers: UIAdaptivePresentationControllerDelegate {
    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        finish([])
    }
}

extension DrivePickers: PHPickerViewControllerDelegate {
    func picker(_ picker: PHPickerViewController, didFinishPicking results: [PHPickerResult]) {
        guard let (done, folder) = close() else { return }
        let group = DispatchGroup()
        let collected = Collected()
        for result in results {
            let provider = result.itemProvider
            let wanted = provider.registeredContentTypes.first { $0.conforms(to: .movie) || $0.conforms(to: .image) }
            guard let wanted else {
                collected.add(missedFile)
                continue
            }
            let suggested = provider.suggestedName
            group.enter()
            _ = provider.loadFileRepresentation(for: wanted, openInPlace: false) { url, _, _ in
                defer { group.leave() }
                guard let url else {
                    collected.add(missedFile)
                    return
                }
                let base = suggested ?? url.deletingPathExtension().lastPathComponent
                let name = url.pathExtension.isEmpty ? base : base + "." + url.pathExtension
                collected.add(keptCopy(of: url, named: name, in: folder) ?? missedFile)
            }
        }
        group.notify(queue: .global(qos: .userInitiated)) {
            report(collected.all, to: done)
        }
    }
}

extension DrivePickers: UIDocumentPickerDelegate {
    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        guard let (done, folder) = close() else { return }
        DispatchQueue.global(qos: .userInitiated).async {
            let paths = urls.map { keptCopy(of: $0, named: $0.lastPathComponent, in: folder) ?? missedFile }
            urls.forEach { try? FileManager.default.removeItem(at: $0) }
            report(paths, to: done)
        }
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        finish([])
    }
}

extension DrivePickers: @preconcurrency VNDocumentCameraViewControllerDelegate {
    func documentCameraViewController(_ controller: VNDocumentCameraViewController, didFinishWith scan: VNDocumentCameraScan) {
        let pages = (0..<scan.pageCount).compactMap { scan.imageOfPage(at: $0).cgImage }
        guard let (done, folder) = close() else { return }
        let name = scanName()
        DispatchQueue.global(qos: .userInitiated).async {
            guard let target = privatePlace(for: name, in: folder) else {
                report([missedFile], to: done)
                return
            }
            let written = writeScannedPDF(pages, to: target) ? sealed(target) : nil
            if written == nil {
                try? FileManager.default.removeItem(at: target.deletingLastPathComponent())
            }
            report([written ?? missedFile], to: done)
        }
    }

    func documentCameraViewControllerDidCancel(_ controller: VNDocumentCameraViewController) {
        finish([])
    }

    func documentCameraViewController(_ controller: VNDocumentCameraViewController, didFailWithError error: Error) {
        finish([missedFile])
    }
}

private func folderURL(_ folder: UnsafePointer<CChar>) -> URL {
    URL(fileURLWithPath: String(cString: folder), isDirectory: true)
}

@_cdecl("kladde_pick_photos")
public func pickPhotos(_ folder: UnsafePointer<CChar>, _ done: @escaping PickedFiles) {
    let place = folderURL(folder)
    DispatchQueue.main.async { MainActor.assumeIsolated { DrivePickers.shared.photos(into: place, done) } }
}

@_cdecl("kladde_pick_documents")
public func pickDocuments(_ folder: UnsafePointer<CChar>, _ done: @escaping PickedFiles) {
    let place = folderURL(folder)
    DispatchQueue.main.async { MainActor.assumeIsolated { DrivePickers.shared.documents(into: place, done) } }
}

@_cdecl("kladde_scan_document")
public func scanDocument(_ folder: UnsafePointer<CChar>, _ done: @escaping PickedFiles) {
    let place = folderURL(folder)
    DispatchQueue.main.async { MainActor.assumeIsolated { DrivePickers.shared.scan(into: place, done) } }
}

@_cdecl("kladde_can_scan")
public func canScan() -> Bool {
    VNDocumentCameraViewController.isSupported
}
