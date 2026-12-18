import AppIntents
import Foundation
import os

typealias ShortcutDone = @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<CChar>?) -> Void
typealias ShortcutRunner = @convention(c) (UnsafePointer<CChar>?, UnsafeMutableRawPointer?, ShortcutDone) -> Void

private let foundPages = 25
private let startChecks = 100
private let startCheckPause = Duration.milliseconds(100)
private let idSeparator: Character = "/"
private let shortcutRunner = OSAllocatedUnfairLock<ShortcutRunner?>(initialState: nil)

@_cdecl("kladde_app_shortcuts_register")
func registerShortcutRunner(_ runner: ShortcutRunner) {
    shortcutRunner.withLock { $0 = runner }
}

enum ShortcutError: Error, CustomLocalizedStringResourceConvertible {
    case notReady
    case notFound
    case noAnswer
    case failed

    init(code: String?) {
        switch code {
        case "notReady": self = .notReady
        case "notFound": self = .notFound
        case "busy", "timeout": self = .noAnswer
        default: self = .failed
        }
    }

    var localizedStringResource: LocalizedStringResource {
        switch self {
        case .notReady: "Open Kladde and set up a notebook first."
        case .notFound: "Kladde could not find this page or notebook."
        case .noAnswer: "Kladde did not answer in time. Try again."
        case .failed: "Kladde could not do that."
        }
    }
}

struct PageRef: Codable, Hashable {
    let space: String
    let id: String

    init?(entityID: String) {
        let parts = entityID.split(separator: idSeparator, omittingEmptySubsequences: false)
        guard parts.count == 2, let space = UUID(uuidString: String(parts[0])),
              let id = UUID(uuidString: String(parts[1])) else { return nil }
        self.space = space.uuidString.lowercased()
        self.id = id.uuidString.lowercased()
    }
}

private struct ShortcutRequest: Encodable {
    let action: String
    var query: String?
    var space: String?
    var limit: Int?
    var pages: [PageRef]?
    var page: PageRef?
    var title: String?
    var text: String?
}

private struct ShortcutReply<Value: Decodable>: Decodable {
    let ok: Bool
    let value: Value?
    let error: String?
}

private struct SpaceInfo: Decodable {
    let id: String
    let title: String
}

private struct PageInfo: Decodable {
    let space: String
    let id: String
    let title: String
    let kind: String
    let book: String
}

private struct SpacesFound: Decodable { let spaces: [SpaceInfo] }
private struct PagesFound: Decodable { let pages: [PageInfo] }
private struct PageSaved: Decodable { let page: PageInfo }
private struct PageText: Decodable { let text: String }
private struct Shown: Decodable {}

private final class WaitingShortcut {
    let resume: (String) -> Void

    init(resume: @escaping (String) -> Void) { self.resume = resume }
}

private func startedRunner() async -> ShortcutRunner? {
    for _ in 0..<startChecks {
        if let runner = shortcutRunner.withLock({ $0 }) { return runner }
        try? await Task.sleep(for: startCheckPause)
    }
    return nil
}

private func shortcutAnswer(to request: ShortcutRequest) async throws -> String {
    guard let run = await startedRunner() else { throw ShortcutError.noAnswer }
    let body = String(decoding: try JSONEncoder().encode(request), as: UTF8.self)
    return await withCheckedContinuation { continuation in
        let waiting = Unmanaged.passRetained(WaitingShortcut { continuation.resume(returning: $0) })
        body.withCString { text in
            run(text, waiting.toOpaque()) { context, reply in
                guard let context else { return }
                let waiting = Unmanaged<WaitingShortcut>.fromOpaque(context).takeRetainedValue()
                waiting.resume(reply.map { String(cString: $0) } ?? "")
            }
        }
    }
}

private func shortcutValue<Value: Decodable>(_ request: ShortcutRequest) async throws -> Value {
    let answer = Data(try await shortcutAnswer(to: request).utf8)
    guard let reply = try? JSONDecoder().decode(ShortcutReply<Value>.self, from: answer) else {
        throw ShortcutError.failed
    }
    guard reply.ok, let value = reply.value else { throw ShortcutError(code: reply.error) }
    return value
}

struct NotebookEntity: AppEntity {
    static let typeDisplayRepresentation = TypeDisplayRepresentation(name: "Notebook")
    static let defaultQuery = NotebookQuery()

    let id: String
    let title: String

    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(title: "\(title)", image: .init(systemName: "books.vertical"))
    }
}

struct NotebookQuery: EntityQuery {
    func entities(for identifiers: [String]) async throws -> [NotebookEntity] {
        try await suggestedEntities().filter { identifiers.contains($0.id) }
    }

    func suggestedEntities() async throws -> [NotebookEntity] {
        let found: SpacesFound = try await shortcutValue(ShortcutRequest(action: "spaces"))
        return found.spaces.map { NotebookEntity(id: $0.id, title: $0.title) }
    }
}

struct PageEntity: AppEntity {
    static let typeDisplayRepresentation = TypeDisplayRepresentation(name: "Page")
    static let defaultQuery = PageQuery()

    let id: String
    let kind: String

    @Property(title: "Title")
    var title: String

    @Property(title: "Notebook")
    var notebook: String

    fileprivate init(_ info: PageInfo) {
        id = info.space + String(idSeparator) + info.id
        kind = info.kind
        title = info.title
        notebook = info.book
    }

    private var symbol: String {
        kind == "database" ? "tablecells" : "doc.text"
    }

    var displayRepresentation: DisplayRepresentation {
        DisplayRepresentation(
            title: title.isEmpty ? "Untitled" : "\(title)",
            subtitle: "\(notebook)",
            image: .init(systemName: symbol)
        )
    }
}

private func pagesMatching(_ query: String, in notebook: NotebookEntity?, limit: Int) async throws -> [PageEntity] {
    let request = ShortcutRequest(action: "findPages", query: query, space: notebook?.id, limit: limit)
    let found: PagesFound = try await shortcutValue(request)
    return found.pages.map(PageEntity.init)
}

struct PageQuery: EntityStringQuery {
    func entities(for identifiers: [String]) async throws -> [PageEntity] {
        let pages = identifiers.compactMap(PageRef.init(entityID:))
        guard !pages.isEmpty else { return [] }
        let found: PagesFound = try await shortcutValue(ShortcutRequest(action: "pages", pages: pages))
        return found.pages.map(PageEntity.init)
    }

    func entities(matching string: String) async throws -> [PageEntity] {
        try await pagesMatching(string, in: nil, limit: foundPages)
    }

    func suggestedEntities() async throws -> [PageEntity] {
        try await pagesMatching("", in: nil, limit: foundPages)
    }
}

private func pageRef(of page: PageEntity) throws -> PageRef {
    guard let ref = PageRef(entityID: page.id) else { throw ShortcutError.notFound }
    return ref
}

struct CreateQuickNoteIntent: AppIntent {
    static let title: LocalizedStringResource = "Create Quick Note"
    static let description = IntentDescription(
        "Saves text as a new quick note without opening Kladde.",
        categoryName: "Capture"
    )
    static let supportedModes: IntentModes = .background
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

    @Parameter(
        title: "Text",
        inputOptions: String.IntentInputOptions(multiline: true),
        requestValueDialog: "What do you want to note?"
    )
    var text: String

    @Parameter(title: "Notebook", description: "Leave empty to use the notebook that is open in Kladde.")
    var notebook: NotebookEntity?

    static var parameterSummary: some ParameterSummary {
        Summary("Save \(\.$text) as a quick note") { \.$notebook }
    }

    func perform() async throws -> some IntentResult & ReturnsValue<PageEntity> {
        let request = ShortcutRequest(action: "quickNote", space: notebook?.id, text: text)
        let saved: PageSaved = try await shortcutValue(request)
        return .result(value: PageEntity(saved.page))
    }
}

struct CreatePageIntent: AppIntent {
    static let title: LocalizedStringResource = "Create Page"
    static let description = IntentDescription(
        "Creates a new page with a title and optional Markdown content.",
        categoryName: "Pages"
    )
    static let supportedModes: IntentModes = .background
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

    @Parameter(title: "Title")
    var name: String

    @Parameter(
        title: "Content",
        description: "Text or Markdown for the new page.",
        inputOptions: String.IntentInputOptions(multiline: true)
    )
    var content: String?

    @Parameter(title: "Notebook", description: "Leave empty to use the notebook that is open in Kladde.")
    var notebook: NotebookEntity?

    static var parameterSummary: some ParameterSummary {
        Summary("Create page \(\.$name)") {
            \.$content
            \.$notebook
        }
    }

    func perform() async throws -> some IntentResult & ReturnsValue<PageEntity> {
        let request = ShortcutRequest(action: "createPage", space: notebook?.id, title: name, text: content ?? "")
        let saved: PageSaved = try await shortcutValue(request)
        return .result(value: PageEntity(saved.page))
    }
}

struct AppendToPageIntent: AppIntent {
    static let title: LocalizedStringResource = "Append to Page"
    static let description = IntentDescription(
        "Adds text or Markdown to the end of a page.",
        categoryName: "Pages"
    )
    static let supportedModes: IntentModes = .background
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

    @Parameter(title: "Text", inputOptions: String.IntentInputOptions(multiline: true))
    var text: String

    @Parameter(title: "Page")
    var page: PageEntity

    static var parameterSummary: some ParameterSummary {
        Summary("Append \(\.$text) to \(\.$page)")
    }

    func perform() async throws -> some IntentResult & ReturnsValue<PageEntity> {
        let request = ShortcutRequest(action: "append", page: try pageRef(of: page), text: text)
        let saved: PageSaved = try await shortcutValue(request)
        return .result(value: PageEntity(saved.page))
    }
}

struct GetPageTextIntent: AppIntent {
    static let title: LocalizedStringResource = "Get Page Text"
    static let description = IntentDescription(
        "Returns the content of a page as Markdown.",
        categoryName: "Pages"
    )
    static let supportedModes: IntentModes = .background
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

    @Parameter(title: "Page")
    var page: PageEntity

    static var parameterSummary: some ParameterSummary {
        Summary("Get the text of \(\.$page)")
    }

    func perform() async throws -> some IntentResult & ReturnsValue<String> {
        let request = ShortcutRequest(action: "pageText", page: try pageRef(of: page))
        let found: PageText = try await shortcutValue(request)
        return .result(value: found.text)
    }
}

struct FindPagesIntent: AppIntent {
    static let title: LocalizedStringResource = "Find Pages"
    static let description = IntentDescription(
        "Searches titles and content and returns the matching pages. Without a search text it returns the most recently changed pages.",
        categoryName: "Pages"
    )
    static let supportedModes: IntentModes = .background
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

    @Parameter(title: "Search Text")
    var query: String?

    @Parameter(title: "Notebook", description: "Leave empty to search all notebooks.")
    var notebook: NotebookEntity?

    @Parameter(title: "Limit", default: 10, inclusiveRange: (1, 50))
    var limit: Int

    static var parameterSummary: some ParameterSummary {
        Summary("Find pages matching \(\.$query)") {
            \.$notebook
            \.$limit
        }
    }

    func perform() async throws -> some IntentResult & ReturnsValue<[PageEntity]> {
        .result(value: try await pagesMatching(query ?? "", in: notebook, limit: limit))
    }
}

struct OpenPageIntent: OpenIntent {
    static let title: LocalizedStringResource = "Open Page"
    static let description = IntentDescription("Opens a page in Kladde.", categoryName: "Pages")
    static let supportedModes: IntentModes = .foreground
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

    @Parameter(title: "Page")
    var target: PageEntity

    static var parameterSummary: some ParameterSummary {
        Summary("Open \(\.$target)")
    }

    func perform() async throws -> some IntentResult {
        let request = ShortcutRequest(action: "openPage", page: try pageRef(of: target))
        let _: Shown = try await shortcutValue(request)
        return .result()
    }
}

struct SearchKladdeIntent: AppIntent {
    static let title: LocalizedStringResource = "Search in Kladde"
    static let description = IntentDescription(
        "Opens the search in Kladde and looks for the text.",
        categoryName: "Search"
    )
    static let supportedModes: IntentModes = .foreground
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

    @Parameter(title: "Search Text")
    var query: String?

    static var parameterSummary: some ParameterSummary {
        Summary("Search Kladde for \(\.$query)")
    }

    func perform() async throws -> some IntentResult {
        let _: Shown = try await shortcutValue(ShortcutRequest(action: "search", query: query ?? ""))
        return .result()
    }
}

struct RecordAudioNoteIntent: AppIntent {
    static let title: LocalizedStringResource = "Record Audio Note"
    static let description = IntentDescription(
        "Opens Kladde and starts recording an audio note.",
        categoryName: "Capture"
    )
    static let supportedModes: IntentModes = .foreground
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

    func perform() async throws -> some IntentResult {
        let _: Shown = try await shortcutValue(ShortcutRequest(action: "record"))
        return .result()
    }
}

struct OpenQuickCaptureIntent: AppIntent {
    static let title: LocalizedStringResource = "Open Quick Capture"
    static let description = IntentDescription(
        "Opens the quick capture in Kladde, ready for typing.",
        categoryName: "Capture"
    )
    static let supportedModes: IntentModes = .foreground
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

    func perform() async throws -> some IntentResult {
        let _: Shown = try await shortcutValue(ShortcutRequest(action: "capture"))
        return .result()
    }
}

struct KladdeShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: CreateQuickNoteIntent(),
            phrases: [
                "Create a quick note in \(.applicationName)",
                "New quick note in \(.applicationName)",
            ],
            shortTitle: "Quick Note",
            systemImageName: "square.and.pencil"
        )
        AppShortcut(
            intent: RecordAudioNoteIntent(),
            phrases: [
                "Record an audio note in \(.applicationName)",
                "New audio note in \(.applicationName)",
            ],
            shortTitle: "Audio Note",
            systemImageName: "mic"
        )
        AppShortcut(
            intent: SearchKladdeIntent(),
            phrases: ["Search in \(.applicationName)"],
            shortTitle: "Search",
            systemImageName: "magnifyingglass"
        )
        AppShortcut(
            intent: OpenPageIntent(),
            phrases: ["Open a page in \(.applicationName)"],
            shortTitle: "Open Page",
            systemImageName: "doc.text"
        )
        AppShortcut(
            intent: CreatePageIntent(),
            phrases: ["Create a page in \(.applicationName)"],
            shortTitle: "New Page",
            systemImageName: "doc.badge.plus"
        )
        AppShortcut(
            intent: OpenQuickCaptureIntent(),
            phrases: ["Open quick capture in \(.applicationName)"],
            shortTitle: "Quick Capture",
            systemImageName: "tray.and.arrow.down"
        )
    }
}
