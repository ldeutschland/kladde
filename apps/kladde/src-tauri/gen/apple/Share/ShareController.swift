import ImageIO
import UIKit
import UniformTypeIdentifiers

private let maxHTMLBytes = 5 * 1024 * 1024
private let maxTitle = 1000
private let maxNote = 4000
private let maxAddress = 2048
private let maxText = 100_000
private let maxImages = 20
private let maxEncodedImage = (10 * 1024 * 1024 + 2) / 3 * 4
private let maxClipBytes = 48 * 1024 * 1024
private let maxArchivedImageBytes = 64 * 1024 * 1024
private let maxPreview = 140
private let maxFiles = 20
private let maxPlaceTitle = 200
private let maxSuggestions = 4
private let maxRecentRows = 6
private let maxEditedRows = 5
private let fewRecents = 3
private let maxFound = 60
private let maxRemembered = 40
private let maxDepth = 32
private let catalogVersion = 1
private let staleCopyAge: TimeInterval = 60 * 60
private let nameStampFormat = "yyyy-MM-dd HH.mm.ss"
private let unknownFileType = "application/octet-stream"
private let closeDelay: Duration = .milliseconds(1800)
private let modeKey = "share.mode"
private let placesKey = "share.places"
private let pathSeparator = " › "
private let accentHex: UInt32 = 0x9065B0
private let darkAccentTextHex: UInt32 = 0xB48FDB

private let german = Locale.preferredLanguages.first?.hasPrefix("de") ?? false

private func words(_ de: String, _ en: String) -> String { german ? de : en }

private func color(_ hex: UInt32) -> UIColor {
    UIColor(red: CGFloat((hex >> 16) & 0xFF) / 255, green: CGFloat((hex >> 8) & 0xFF) / 255,
            blue: CGFloat(hex & 0xFF) / 255, alpha: 1)
}

private let accent = color(accentHex)
private let accentTint = UIColor { $0.userInterfaceStyle == .dark ? color(darkAccentTextHex) : accent }

private func clipped(_ text: String, _ limit: Int) -> String {
    var view = String.UnicodeScalarView()
    view.append(contentsOf: text.unicodeScalars.prefix(limit))
    return String(view)
}

private func plainTitle(_ text: String) -> String {
    let visible = text.unicodeScalars.lazy.filter { $0.properties.generalCategory != .control }
    var view = String.UnicodeScalarView()
    view.append(contentsOf: visible.prefix(maxPlaceTitle))
    return String(view).trimmingCharacters(in: .whitespaces)
}

private func firstLine(_ text: String) -> String {
    let lines = text.split(whereSeparator: \.isNewline)
    let line = lines.first { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
    return plainTitle(line.map(String.init) ?? "")
}

private func folded(_ text: String) -> String {
    text.folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive], locale: nil)
}

private func webAddress(_ text: String) -> URL? {
    let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
    guard trimmed.utf8.count <= maxAddress, !trimmed.contains(where: \.isWhitespace),
          let url = URL(string: trimmed), ["http", "https"].contains(url.scheme?.lowercased() ?? ""),
          url.host?.isEmpty == false else { return nil }
    return url
}

enum ShareFailure: Error {
    case unsupported
    case fileTooLarge
}

enum FileKind {
    case image, movie, other

    init(type: String) {
        self = type.hasPrefix("image/") ? .image : type.hasPrefix("video/") ? .movie : .other
    }

    var word: String {
        switch self {
        case .image: words("Bild", "Image")
        case .movie: words("Video", "Video")
        case .other: words("Datei", "File")
        }
    }

    var symbol: String {
        switch self {
        case .image: "photo"
        case .movie: "film"
        case .other: "doc"
        }
    }
}

struct SharedFile {
    let name: String
    let type: String
    let copy: URL
    let size: Int

    var kind: FileKind { FileKind(type: type) }
}

struct Picture: Encodable {
    let url: String
    let data: String
}

struct WebPage {
    let url: URL
    let title: String
    let html: String
    let selection: String
    var images: [Picture] = []

    var shownTitle: String { plainTitle(title.isEmpty ? url.host() ?? url.absoluteString : title) }
}

enum ContentKind: String, Codable {
    case page, text, files
}

enum Shared {
    case page(WebPage)
    case files([SharedFile])
    case text(String)

    var kind: ContentKind {
        switch self {
        case .page: .page
        case .files: .files
        case .text: .text
        }
    }
}

enum PlaceKind: String {
    case quickNotes, webClips, notebook, page, database, folder, driveInbox
}

struct Place: Hashable {
    let kind: PlaceKind
    var space: UUID?
    var id: UUID?

    init(_ kind: PlaceKind, space: UUID? = nil, id: UUID? = nil) {
        self.kind = kind
        self.space = space
        self.id = id
    }

    init?(key: String) {
        let parts = key.split(separator: "/", omittingEmptySubsequences: false).map(String.init)
        guard parts.count == 3, let kind = PlaceKind(rawValue: parts[0]) else { return nil }
        self.init(kind, space: UUID(uuidString: parts[1]), id: UUID(uuidString: parts[2]))
        guard isComplete else { return nil }
    }

    var key: String {
        [kind.rawValue, space?.uuidString ?? "", id?.uuidString ?? ""].joined(separator: "/")
    }

    var isComplete: Bool {
        switch kind {
        case .quickNotes, .webClips: id == nil
        case .driveInbox: space == nil && id == nil
        case .notebook: space != nil && id == nil
        case .page, .database, .folder: space != nil && id != nil
        }
    }

    var header: [String: String] {
        var place = ["kind": kind.rawValue]
        place["space"] = space?.uuidString.lowercased()
        place["id"] = id?.uuidString.lowercased()
        return place
    }

    var appends: Bool { kind == .page }

    var takesClipModes: Bool { kind != .quickNotes }

    var namesDatabaseInSettings: Bool { kind == .quickNotes || kind == .webClips }

    func takes(_ content: ContentKind) -> Bool {
        switch kind {
        case .folder, .driveInbox: content == .files
        case .webClips: content == .page
        case .quickNotes, .notebook, .page, .database: true
        }
    }
}

struct CatalogFile: Decodable {
    struct Space: Decodable {
        let id: UUID
        let title: String
        let drive: Bool
    }

    struct Entry: Decodable {
        let id: UUID
        let space: Int
        let kind: String
        let title: String
        let parent: UUID?
        let edited: Int64
    }

    let version: Int
    let opened: Int?
    let driveOff: Bool?
    let spaces: [Space]
    let places: [Entry]
}

struct PlaceLabel {
    let title: String
    let detail: String
    let symbol: String
}

final class PlaceCatalog {
    struct Node {
        let id: UUID
        let space: UUID
        let kind: String
        let title: String
        let parent: UUID?
        let edited: Int64
        let folded: String
    }

    struct Book {
        let id: UUID
        let title: String
    }

    static let unknown = PlaceCatalog(file: nil)

    let isKnown: Bool
    let books: [Book]
    let drive: UUID?
    let driveOff: Bool
    let opened: UUID?
    private let nodes: [UUID: Node]
    private let children: [UUID: [UUID]]

    init(file: CatalogFile?) {
        let spaces = file?.spaces ?? []
        isKnown = file != nil
        books = spaces.filter { !$0.drive }.map { Book(id: $0.id, title: plainTitle($0.title)) }
        drive = spaces.first(where: \.drive)?.id
        driveOff = file?.driveOff ?? false
        let openedSpace = file?.opened.flatMap { spaces.indices.contains($0) ? spaces[$0] : nil }
        opened = openedSpace?.drive == false ? openedSpace?.id : nil
        nodes = Self.indexed(file?.places ?? [], spaces: spaces)
        children = Self.grouped(nodes)
    }

    static func load() -> PlaceCatalog {
        guard let data = try? ShareCatalog.read(),
              let file = try? JSONDecoder().decode(CatalogFile.self, from: data),
              file.version == catalogVersion else { return .unknown }
        return PlaceCatalog(file: file)
    }

    private static func indexed(_ entries: [CatalogFile.Entry], spaces: [CatalogFile.Space]) -> [UUID: Node] {
        var nodes: [UUID: Node] = [:]
        for entry in entries where spaces.indices.contains(entry.space) {
            let title = plainTitle(entry.title)
            nodes[entry.id] = Node(id: entry.id, space: spaces[entry.space].id, kind: entry.kind, title: title,
                                   parent: entry.parent, edited: entry.edited, folded: folded(title))
        }
        return nodes
    }

    private static func grouped(_ nodes: [UUID: Node]) -> [UUID: [UUID]] {
        var groups: [UUID: [Node]] = [:]
        for node in nodes.values {
            let parent = node.parent.flatMap { nodes[$0] }
            let owner = parent.map { $0.space == node.space && $0.id != node.id } == true ? parent?.id : nil
            groups[owner ?? node.space, default: []].append(node)
        }
        return groups.mapValues { group in
            group.sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }.map(\.id)
        }
    }

    func node(_ id: UUID?) -> Node? {
        id.flatMap { nodes[$0] }
    }

    func children(of owner: UUID) -> [Node] {
        (children[owner] ?? []).compactMap { nodes[$0] }
    }

    func hasChildren(_ owner: UUID) -> Bool {
        !(children[owner] ?? []).isEmpty
    }

    func book(_ space: UUID?) -> Book? {
        books.first { $0.id == space }
    }

    func ancestors(of node: Node) -> [Node] {
        var found: [Node] = []
        var next = self.node(node.parent)
        while let current = next, current.space == node.space, found.count < maxDepth, current.id != node.id {
            found.insert(current, at: 0)
            next = self.node(current.parent)
        }
        return found
    }

    func path(of node: Node) -> String {
        let root = node.space == drive ? "Drive" : book(node.space)?.title ?? ""
        return ([root] + ancestors(of: node).map { shownTitle($0.title) }).filter { !$0.isEmpty }
            .joined(separator: pathSeparator)
    }

    func place(of node: Node) -> Place {
        switch node.kind {
        case "database": Place(.database, space: node.space, id: node.id)
        case "folder": Place(.folder, space: node.space, id: node.id)
        default: Place(.page, space: node.space, id: node.id)
        }
    }

    func knows(_ place: Place) -> Bool {
        guard place.isComplete else { return false }
        switch place.kind {
        case .quickNotes, .webClips: return place.space == nil || book(place.space) != nil
        case .notebook: return book(place.space) != nil
        case .driveInbox: return !driveOff
        case .folder where place.id == place.space: return drive != nil && place.space == drive
        case .page, .database, .folder:
            guard let node = node(place.id) else { return false }
            return node.space == place.space && self.place(of: node).kind == place.kind
        }
    }

    func search(_ query: String) -> [Node] {
        let wanted = folded(query.trimmingCharacters(in: .whitespacesAndNewlines))
        guard !wanted.isEmpty else { return [] }
        let found = nodes.values.compactMap { node -> (Node, Int)? in
            guard let range = node.folded.range(of: wanted) else { return nil }
            if range.lowerBound == node.folded.startIndex { return (node, 0) }
            let before = node.folded[node.folded.index(before: range.lowerBound)]
            return (node, before.isLetter || before.isNumber ? 2 : 1)
        }
        let ranked = found.sorted { left, right in
            if left.1 != right.1 { return left.1 < right.1 }
            if (left.0.kind == "row") != (right.0.kind == "row") { return right.0.kind == "row" }
            return left.0.edited > right.0.edited
        }
        return ranked.prefix(maxFound).map(\.0)
    }

    func recentlyEdited(_ limit: Int) -> [Node] {
        let pages = nodes.values.filter { $0.kind == "page" || $0.kind == "database" }
        return Array(pages.sorted { $0.edited > $1.edited }.prefix(limit))
    }

    func defaults(for content: ContentKind) -> [Place] {
        let space = opened ?? books.first?.id
        var places: [Place] = []
        if content == .files, !driveOff { places.append(Place(.driveInbox)) }
        if content == .page { places.append(Place(.webClips, space: space)) }
        places.append(Place(.quickNotes, space: space))
        return places
    }

    private func bookSuffix(_ space: UUID?, inTree: Bool) -> String {
        guard !inTree, books.count > 1, let book = book(space) else { return "" }
        return pathSeparator + book.title
    }

    func label(for place: Place, inTree: Bool = false) -> PlaceLabel {
        switch place.kind {
        case .quickNotes:
            PlaceLabel(title: words("Schnellnotizen", "Quick notes"),
                       detail: words("Neue Notiz", "New note") + bookSuffix(place.space, inTree: inTree),
                       symbol: "note.text")
        case .webClips:
            PlaceLabel(title: words("Web-Clips", "Web clips"),
                       detail: words("Neuer Clip", "New clip") + bookSuffix(place.space, inTree: inTree),
                       symbol: "globe")
        case .notebook:
            PlaceLabel(title: book(place.space)?.title ?? words("Notizbuch", "Notebook"),
                       detail: words("Neue Seite", "New page"), symbol: "book.closed")
        case .driveInbox:
            PlaceLabel(title: words("Eingang", "Inbox"), detail: "Drive", symbol: "tray")
        case .folder where place.id == place.space:
            PlaceLabel(title: "Drive", detail: words("Hauptordner", "Top folder"), symbol: "externaldrive")
        case .page, .database, .folder:
            nodeLabel(place, inTree: inTree)
        }
    }

    private func nodeLabel(_ place: Place, inTree: Bool) -> PlaceLabel {
        guard let node = node(place.id) else {
            return PlaceLabel(title: words("Ohne Titel", "Untitled"), detail: "", symbol: "doc")
        }
        let path = inTree ? "" : path(of: node)
        let title = shownTitle(node.title)
        switch place.kind {
        case .database:
            return PlaceLabel(title: title, detail: joined(words("Neuer Eintrag", "New entry"), path),
                              symbol: "tablecells")
        case .folder:
            return PlaceLabel(title: title, detail: path, symbol: "folder")
        default:
            return PlaceLabel(title: title, detail: joined(words("Anhängen", "Append"), path),
                              symbol: node.kind == "row" ? "doc.plaintext" : "doc.text")
        }
    }

    private func joined(_ action: String, _ path: String) -> String {
        path.isEmpty ? action : action + pathSeparator + path
    }
}

private func shownTitle(_ title: String) -> String {
    title.isEmpty ? words("Ohne Titel", "Untitled") : title
}

struct UsedPlace: Codable {
    let place: String
    let content: ContentKind
    var used: Double
    var uses: Int
}

func uniquePlaces(_ places: [Place]) -> [Place] {
    var seen = Set<String>()
    return places.filter { seen.insert($0.key).inserted }
}

struct RecentPlaces {
    let sameContent: [Place]
    let otherContent: [Place]

    var all: [Place] { uniquePlaces(sameContent + otherContent) }
}

enum PlaceMemory {
    private static func all() -> [UsedPlace] {
        guard let data = UserDefaults.standard.data(forKey: placesKey) else { return [] }
        return (try? JSONDecoder().decode([UsedPlace].self, from: data)) ?? []
    }

    private static func places(_ used: [UsedPlace], for content: ContentKind, in catalog: PlaceCatalog) -> [Place] {
        used.compactMap { Place(key: $0.place) }.filter { $0.takes(content) && catalog.knows($0) }
    }

    static func recent(for content: ContentKind, in catalog: PlaceCatalog) -> RecentPlaces {
        let used = all().sorted { $0.used > $1.used }
        return RecentPlaces(sameContent: places(used.filter { $0.content == content }, for: content, in: catalog),
                            otherContent: places(used.filter { $0.content != content }, for: content, in: catalog))
    }

    static func remember(_ place: Place, for content: ContentKind) {
        var used = all()
        let now = Date().timeIntervalSince1970
        if let index = used.firstIndex(where: { $0.place == place.key && $0.content == content }) {
            used[index].used = now
            used[index].uses += 1
        } else {
            used.append(UsedPlace(place: place.key, content: content, used: now, uses: 1))
        }
        let kept = used.sorted { $0.used > $1.used }.prefix(maxRemembered)
        UserDefaults.standard.set(try? JSONEncoder().encode(Array(kept)), forKey: placesKey)
    }
}

enum ClipMode: String {
    case selection, article, page, link

    var label: String {
        switch self {
        case .selection: words("Auswahl", "Selection")
        case .article: words("Artikel", "Article")
        case .page: words("Ganze Seite", "Whole page")
        case .link: words("Link", "Link")
        }
    }

    func detail(appending: Bool) -> String {
        switch self {
        case .selection: words("Nur der Text, den du markiert hast", "Only the text you selected")
        case .article: words("Haupttext mit Bildern, ohne Menüs und Werbung", "Main text with images, without menus and ads")
        case .page: words("Alles, was die Seite gerade zeigt", "Everything the page shows right now")
        case .link where appending: words("Titel und Adresse als Link", "Title and address as a link")
        case .link: words("Speichert die Adresse. Beim nächsten Öffnen holt Kladde den Artikel, sofern die Seite es zulässt.",
                          "Saves the address. Next time you open Kladde, it fetches the article if the page allows it.")
        }
    }

    var symbol: String {
        switch self {
        case .selection: "text.quote"
        case .article: "newspaper"
        case .page: "doc.richtext"
        case .link: "link"
        }
    }

    static func available(for page: WebPage) -> [ClipMode] {
        var modes: [ClipMode] = []
        if !page.selection.isEmpty, page.selection.utf8.count <= maxHTMLBytes { modes.append(.selection) }
        if !page.html.isEmpty, page.html.utf8.count <= maxHTMLBytes { modes += [.article, .page] }
        return modes + [.link]
    }

    static func preferred(in modes: [ClipMode], remembered: ClipMode?) -> ClipMode {
        if modes.contains(.selection) { return .selection }
        if let remembered, modes.contains(remembered) { return remembered }
        return modes.first ?? .link
    }

    static var remembered: ClipMode? {
        UserDefaults.standard.string(forKey: modeKey).flatMap(ClipMode.init(rawValue:))
    }

    static func remember(_ mode: ClipMode) {
        guard mode != .selection else { return }
        UserDefaults.standard.set(mode.rawValue, forKey: modeKey)
    }
}

struct ShareChoice {
    var place: Place
    var mode: ClipMode
    var note = ""

    static func initial(for shared: Shared, suggestions: [Place]) -> ShareChoice {
        let modes = if case .page(let page) = shared { ClipMode.available(for: page) } else { [ClipMode.link] }
        return ShareChoice(place: suggestions.first ?? Place(.quickNotes),
                           mode: ClipMode.preferred(in: modes, remembered: ClipMode.remembered))
    }
}

func suggestedPlaces(for content: ContentKind, in catalog: PlaceCatalog) -> [Place] {
    let recent = PlaceMemory.recent(for: content, in: catalog)
    let candidates = recent.sameContent + catalog.defaults(for: content) + recent.otherContent
    return Array(uniquePlaces(candidates).prefix(maxSuggestions))
}

struct Preview {
    let title: String
    let detail: String
    let symbol: String

    init(_ shared: Shared) {
        switch shared {
        case .page(let page):
            let host = page.url.host() ?? page.url.absoluteString
            title = page.title.isEmpty ? host : clipped(page.title, maxPreview)
            detail = host
            symbol = "safari"
        case .files(let files) where files.count == 1:
            let file = files[0]
            title = clipped(file.name, maxPreview)
            detail = file.kind.word
            symbol = file.kind.symbol
        case .files(let files):
            let total = Int64(files.reduce(0) { $0 + $1.size })
            title = words("\(files.count) Dateien", "\(files.count) files")
            detail = ByteCountFormatter.string(fromByteCount: total, countStyle: .file)
            symbol = "doc.on.doc"
        case .text(let text):
            title = clipped(text.trimmingCharacters(in: .whitespacesAndNewlines), maxPreview)
            detail = words("Text", "Text")
            symbol = "text.alignleft"
        }
    }
}

struct ClipMessage: Encodable {
    let version = 1
    let kind: String
    let url: String
    let title: String
    let note: String
    let html: String
    let target: String
    let images: [Picture]

    init(page: WebPage, mode: ClipMode, note: String) {
        kind = mode.rawValue
        url = page.url.absoluteString
        title = clipped(page.title, maxTitle)
        self.note = clipped(note.trimmingCharacters(in: .whitespacesAndNewlines), maxNote)
        html = mode == .selection ? page.selection : mode == .link ? "" : page.html
        target = mode == .link ? page.url.absoluteString : ""
        images = mode == .link ? [] : page.images
    }
}

enum SharedLoader {
    static func load(_ providers: [NSItemProvider]) async throws -> Shared {
        let pageType = UTType.propertyList.identifier
        if let provider = providers.first(where: { $0.hasItemConformingToTypeIdentifier(pageType) }),
           let page = try? await page(from: provider) {
            return .page(page)
        }
        for provider in providers {
            if let address = try? await sharedAddress(from: provider) { return link(address) }
        }
        let files = try await files(from: providers)
        if !files.isEmpty { return .files(files) }
        for provider in providers {
            if let shared = try await text(from: provider) { return shared }
        }
        throw ShareFailure.unsupported
    }

    private static func sharedAddress(from provider: NSItemProvider) async throws -> URL? {
        if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier),
           let url = try await provider.loadItem(forTypeIdentifier: UTType.url.identifier) as? URL,
           let web = webAddress(url.absoluteString) {
            return web
        }
        guard let text = try await plainText(from: provider), text.utf8.count <= maxText else { return nil }
        return webAddress(text)
    }

    private static func plainText(from provider: NSItemProvider) async throws -> String? {
        guard provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) else { return nil }
        let item = try await provider.loadItem(forTypeIdentifier: UTType.plainText.identifier)
        if let text = item as? String { return text }
        guard let data = item as? Data, !SharedFileLoader.namesTextFile(provider) else { return nil }
        return String(data: data, encoding: .utf8)
    }

    private static func page(from provider: NSItemProvider) async throws -> WebPage? {
        let item = try await provider.loadItem(forTypeIdentifier: UTType.propertyList.identifier)
        guard let values = item as? NSDictionary,
              let results = values[NSExtensionJavaScriptPreprocessingResultsKey] as? [String: Any],
              let url = webAddress(results["url"] as? String ?? "") else { return nil }
        return WebPage(url: url, title: results["title"] as? String ?? "",
                       html: results["html"] as? String ?? "", selection: results["selection"] as? String ?? "",
                       images: pictures(results["images"]))
    }

    private static func pictures(_ value: Any?) -> [Picture] {
        let raw = value as? [[String: String]] ?? []
        let valid = raw.compactMap { item -> Picture? in
            guard let address = item["url"], let data = item["data"], webAddress(address) != nil,
                  !data.isEmpty, data.utf8.count <= maxEncodedImage else { return nil }
            return Picture(url: address, data: data)
        }
        return Array(valid.prefix(maxImages))
    }

    private static func link(_ url: URL) -> Shared {
        .page(WebPage(url: url, title: "", html: "", selection: ""))
    }

    private static func files(from providers: [NSItemProvider]) async throws -> [SharedFile] {
        var found: [SharedFile] = []
        do {
            for provider in providers.prefix(maxFiles) {
                guard let type = await SharedFileLoader.fileType(of: provider) else { continue }
                found.append(try await SharedFileLoader.file(from: provider, type: type))
            }
        } catch {
            LeftCopies.remove(.files(found))
            throw error
        }
        return found
    }

    private static func text(from provider: NSItemProvider) async throws -> Shared? {
        guard let text = try await plainText(from: provider) else { return nil }
        guard text.utf8.count <= maxText else { throw CocoaError(.fileReadTooLarge) }
        return .text(text)
    }
}

enum SharedFileLoader {
    private struct LoadedFile {
        let copy: URL
        let original: URL
        let size: Int
    }

    static func fileType(of provider: NSItemProvider) async -> UTType? {
        let types = provider.registeredContentTypes.filter { type in
            type.conforms(to: .data) && !type.conforms(to: .plainText) && !type.conforms(to: .url)
                && !type.conforms(to: .propertyList)
        }
        if let found = types.first(where: { $0.preferredFilenameExtension != nil }) ?? types.first { return found }
        guard await holdsTextFile(provider) else { return nil }
        return provider.registeredContentTypes.first { $0.conforms(to: .plainText) }
    }

    static func namesTextFile(_ provider: NSItemProvider) -> Bool {
        if provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) { return true }
        let suffix = ((provider.suggestedName ?? "") as NSString).pathExtension
        return UTType(filenameExtension: suffix)?.conforms(to: .text) == true
    }

    private static func holdsTextFile(_ provider: NSItemProvider) async -> Bool {
        guard provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier),
              let item = try? await provider.loadItem(forTypeIdentifier: UTType.plainText.identifier) else { return false }
        return (item as? URL)?.isFileURL == true || (item is Data && namesTextFile(provider))
    }

    static func file(from provider: NSItemProvider, type: UTType) async throws -> SharedFile {
        let loaded = try await loadedCopy(from: provider, type: type)
        do {
            let format = try settledFormat(of: loaded, type: type)
            let size = try checkedSize(of: loaded.copy)
            let name = fileName(suggested: provider.suggestedName, original: loaded.original, type: type, format: format)
            return SharedFile(name: name, type: mimeType(of: format), copy: loaded.copy, size: size)
        } catch {
            try? FileManager.default.removeItem(at: loaded.copy)
            throw error
        }
    }

    private static func loadedCopy(from provider: NSItemProvider, type: UTType) async throws -> LoadedFile {
        try await withCheckedThrowingContinuation { continuation in
            _ = provider.loadFileRepresentation(for: type, openInPlace: false) { url, _, error in
                continuation.resume(with: Result { try keep(url, error: error) })
            }
        }
    }

    private static func keep(_ url: URL?, error: Error?) throws -> LoadedFile {
        if let error { throw error }
        guard let url else { throw ShareFailure.unsupported }
        let size = try checkedSize(of: url)
        let copy = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.copyItem(at: url, to: copy)
        return LoadedFile(copy: copy, original: url, size: size)
    }

    private static func checkedSize(of file: URL) throws -> Int {
        guard let size = try file.resourceValues(forKeys: [.fileSizeKey]).fileSize, size > 0 else {
            throw ShareFailure.unsupported
        }
        guard Int64(size) <= ShareQueue.largestDriveFile else { throw ShareFailure.fileTooLarge }
        return size
    }

    private static func settledFormat(of loaded: LoadedFile, type: UTType) throws -> UTType {
        guard type.preferredFilenameExtension == nil, type.conforms(to: .image) else {
            return UTType(filenameExtension: loaded.original.pathExtension) ?? type
        }
        if let found = imageFormat(of: loaded.copy) { return found }
        guard loaded.size <= maxArchivedImageBytes else { throw ShareFailure.unsupported }
        try rewriteArchivedImage(at: loaded.copy)
        return .png
    }

    private static func imageFormat(of file: URL) -> UTType? {
        guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
              let identifier = CGImageSourceGetType(source),
              let format = UTType(identifier as String),
              format.conforms(to: .image), format.preferredFilenameExtension != nil else { return nil }
        return format
    }

    private static func rewriteArchivedImage(at file: URL) throws {
        let archive = try Data(contentsOf: file)
        guard let image = try? NSKeyedUnarchiver.unarchivedObject(ofClass: UIImage.self, from: archive),
              let data = uprightPNG(image) else { throw ShareFailure.unsupported }
        try data.write(to: file, options: .atomic)
    }

    private static func uprightPNG(_ image: UIImage) -> Data? {
        guard image.imageOrientation != .up else { return image.pngData() }
        let format = UIGraphicsImageRendererFormat()
        format.scale = image.scale
        format.preferredRange = .standard
        return UIGraphicsImageRenderer(size: image.size, format: format).pngData { _ in image.draw(at: .zero) }
    }

    private static func mimeType(of format: UTType) -> String {
        format.conforms(to: .pdf) ? "application/pdf" : format.preferredMIMEType ?? unknownFileType
    }

    private static func fileName(suggested: String?, original: URL, type: UTType, format: UTType) -> String {
        let stem = stemName(suggested: suggested, original: original, type: type, format: format)
        guard !hasExtension(stem, of: format), let suffix = fileExtension(original: original, format: format) else {
            return stem
        }
        return stem + "." + suffix
    }

    private static func stemName(suggested: String?, original: URL, type: UTType, format: UTType) -> String {
        if let suggested = suggested?.trimmingCharacters(in: .whitespacesAndNewlines), !suggested.isEmpty {
            return suggested
        }
        let namedAfterType = original.deletingPathExtension().lastPathComponent == type.localizedDescription
        return namedAfterType ? generatedName(for: format) : original.lastPathComponent
    }

    private static func generatedName(for format: UTType) -> String {
        let stamp = DateFormatter()
        stamp.locale = Locale(identifier: "en_US_POSIX")
        stamp.dateFormat = nameStampFormat
        return FileKind(type: mimeType(of: format)).word + " " + stamp.string(from: Date())
    }

    private static func hasExtension(_ name: String, of format: UTType) -> Bool {
        UTType(filenameExtension: (name as NSString).pathExtension)?.conforms(to: format) == true
    }

    private static func fileExtension(original: URL, format: UTType) -> String? {
        UTType(filenameExtension: original.pathExtension) == format ? original.pathExtension : format.preferredFilenameExtension
    }
}

enum LeftCopies {
    static func sweep() {
        let manager = FileManager.default
        let keys: [URLResourceKey] = [.contentModificationDateKey, .isRegularFileKey]
        let found = (try? manager.contentsOfDirectory(at: manager.temporaryDirectory, includingPropertiesForKeys: keys)) ?? []
        for file in found where UUID(uuidString: file.lastPathComponent) != nil {
            guard let values = try? file.resourceValues(forKeys: Set(keys)), values.isRegularFile == true,
                  let changed = values.contentModificationDate,
                  Date().timeIntervalSince(changed) >= staleCopyAge else { continue }
            try? manager.removeItem(at: file)
        }
    }

    static func remove(_ shared: Shared?) {
        guard case .files(let files) = shared else { return }
        files.forEach { try? FileManager.default.removeItem(at: $0.copy) }
    }
}

enum ShareStore {
    private enum Content: String {
        case file, text, clip
    }

    static func save(_ shared: Shared, choice: ShareChoice) throws {
        let batch = UUID()
        switch shared {
        case .page(let page): try savePage(page, choice: choice, batch: batch)
        case .text(let text): try saveText(text, title: firstLine(text), place: choice.place, batch: batch)
        case .files(let files):
            try saveFiles(files, place: choice.place, batch: batch)
            LeftCopies.remove(shared)
        }
    }

    private static func route(_ content: Content, batch: UUID, index: Int, title: String, place: Place) -> [String: Any] {
        ["content": content.rawValue, "batch": batch.uuidString.lowercased(), "index": index,
         "title": plainTitle(title), "place": place.header]
    }

    private static func savePage(_ page: WebPage, choice: ShareChoice, batch: UUID) throws {
        let title = page.shownTitle
        if !choice.place.takesClipModes {
            return try saveText(quickNote(page, note: choice.note), title: title, place: choice.place, batch: batch)
        }
        if choice.place.appends, choice.mode == .link {
            return try saveText(linkNote(page, note: choice.note), title: title, place: choice.place, batch: batch)
        }
        let message = try JSONEncoder().encode(ClipMessage(page: page, mode: choice.mode, note: choice.note))
        guard message.count <= maxClipBytes else { throw CocoaError(.fileReadTooLarge) }
        try ShareQueue.saveData(message, name: "Clip.json", type: "application/json",
                                share: route(.clip, batch: batch, index: 0, title: title, place: choice.place))
    }

    private static func saveText(_ text: String, title: String, place: Place, batch: UUID) throws {
        try ShareQueue.saveData(Data(text.utf8), name: "Text.txt", type: "text/plain",
                                share: route(.text, batch: batch, index: 0, title: title, place: place))
    }

    private static func saveFiles(_ files: [SharedFile], place: Place, batch: UUID) throws {
        let title = files.count == 1 ? files[0].name : words("\(files.count) Dateien", "\(files.count) files")
        var queued: [UUID] = []
        do {
            for (index, file) in files.enumerated() {
                let share = route(.file, batch: batch, index: index, title: title, place: place)
                queued.append(try ShareQueue.saveStreamed(source: file.copy, name: file.name, type: file.type, share: share))
            }
        } catch {
            queued.forEach { try? ShareQueue.remove($0, from: .drive) }
            throw error
        }
    }

    private static func cleanNote(_ note: String) -> String {
        clipped(note.trimmingCharacters(in: .whitespacesAndNewlines), maxNote)
    }

    private static func quickNote(_ page: WebPage, note: String) -> String {
        let title = page.title.split(whereSeparator: \.isNewline).joined(separator: " ")
        let lines = [clipped(title, maxTitle), page.url.absoluteString, cleanNote(note)]
        return lines.filter { !$0.isEmpty }.joined(separator: "\n")
    }

    private static func linkNote(_ page: WebPage, note: String) -> String {
        let label = page.shownTitle.replacingOccurrences(of: "[", with: "\\[").replacingOccurrences(of: "]", with: "\\]")
        let link = "[\(label)](<\(page.url.absoluteString)>)"
        return [link, cleanNote(note)].filter { !$0.isEmpty }.joined(separator: "\n\n")
    }

    static func message(for error: Error) -> String {
        switch error {
        case ShareFailure.unsupported:
            words("Dieser Inhalt lässt sich nicht in Kladde speichern.", "This content can’t be saved to Kladde.")
        case ShareFailure.fileTooLarge:
            words("Die Datei ist größer als 2 GB.", "The file is larger than 2 GB.")
        case ShareQueueError.deviceFull:
            words("Auf diesem iPhone ist nicht genug Speicher frei.", "There isn’t enough free storage on this iPhone.")
        case CocoaError.fileWriteOutOfSpace:
            words("In Kladde warten schon viele Einträge. Öffne Kladde einmal, dann ist wieder Platz.",
                  "Many items are already waiting for Kladde. Open Kladde once to make room.")
        case CocoaError.fileReadTooLarge:
            words("Der Inhalt ist zu groß. Speichere die Seite als Link.", "The content is too large. Save the page as a link instead.")
        case CocoaError.fileReadNoPermission, CocoaError.fileWriteNoPermission:
            words("Kladde kann gerade nicht speichern. Entsperre dein iPhone und versuche es erneut.",
                  "Kladde can’t save right now. Unlock your iPhone and try again.")
        default:
            words("Speichern fehlgeschlagen: ", "Saving failed: ") + error.localizedDescription
        }
    }
}

protocol ShareHost: AnyObject {
    var providers: [NSItemProvider] { get }
    func complete()
    func cancel()
}

private let barInset: CGFloat = 12

final class ShareController: UIViewController, ShareHost {
    override func viewDidLoad() {
        super.viewDidLoad()
        LeftCopies.sweep()
        let navigation = UINavigationController(rootViewController: ShareForm(host: self))
        navigation.additionalSafeAreaInsets.top = barInset
        addChild(navigation)
        navigation.view.frame = view.bounds
        navigation.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(navigation.view)
        navigation.didMove(toParent: self)
    }

    var providers: [NSItemProvider] {
        (extensionContext?.inputItems as? [NSExtensionItem])?.flatMap { $0.attachments ?? [] } ?? []
    }

    func complete() {
        extensionContext?.completeRequest(returningItems: nil)
    }

    func cancel() {
        extensionContext?.cancelRequest(withError: CocoaError(.userCancelled))
    }
}

private let cellID = "option"
private let statusIconSize: CGFloat = 48
private let rowPadding: CGFloat = 3
private let buttonInset: CGFloat = 10
private let minimumNoteHeight: CGFloat = 32
private let reloadDuration = 0.2

private struct Option {
    let title: String
    let detail: String
    let symbol: String
}

private func optionContent(_ option: Option) -> UIListContentConfiguration {
    var content = UIListContentConfiguration.subtitleCell()
    content.text = option.title
    content.secondaryText = option.detail
    content.secondaryTextProperties.color = .secondaryLabel
    content.image = UIImage(systemName: option.symbol)
    content.textToSecondaryTextVerticalPadding = rowPadding
    return content
}

private func placeContent(_ label: PlaceLabel) -> UIListContentConfiguration {
    var content = optionContent(Option(title: label.title, detail: label.detail, symbol: label.symbol))
    content.secondaryTextProperties.numberOfLines = 1
    content.secondaryTextProperties.lineBreakMode = .byTruncatingHead
    return content
}

final class ShareForm: UIViewController {
    private enum Section { case preview, place, content, note }

    private weak var host: ShareHost?
    private var started = false
    private var shared: Shared?
    private var catalog = PlaceCatalog.unknown
    private var suggestions: [Place] = []
    private var choice = ShareChoice(place: Place(.quickNotes), mode: .link)
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)
    private let buttonBar = UIView()
    private let saveButton = UIButton(configuration: .filled())
    private let noteCell = UITableViewCell(style: .default, reuseIdentifier: nil)
    private let noteField = UITextField()
    private let statusStack = UIStackView()
    private let spinner = UIActivityIndicatorView(style: .large)
    private let statusIcon = UIImageView()
    private let statusTitle = UILabel()
    private let statusDetail = UILabel()

    init(host: ShareHost) {
        self.host = host
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = .systemGroupedBackground
        view.tintColor = accentTint
        navigationController?.view.tintColor = accentTint
        prepareNavigation()
        prepareTable()
        prepareNote()
        prepareSaveButton()
        prepareStatus()
        layout()
        showStatus(symbol: nil, color: .label, title: words("Inhalt wird gelesen …", "Reading content…"), detail: "")
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        guard shared != nil else { return }
        tableView.reloadData()
        updateSaveButton()
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !started else { return }
        started = true
        let providers = host?.providers ?? []
        Task { @MainActor in
            async let loadedCatalog = Task.detached(priority: .userInitiated) { PlaceCatalog.load() }.value
            do {
                let content = try await SharedLoader.load(providers)
                show(content, catalog: await loadedCatalog)
            } catch { fail(error) }
        }
    }

    private func prepareNavigation() {
        navigationItem.title = words("In Kladde sichern", "Save to Kladde")
        navigationItem.backButtonDisplayMode = .minimal
        setCloseTitle(words("Abbrechen", "Cancel"))
    }

    private func setCloseTitle(_ title: String) {
        navigationItem.leftBarButtonItem = UIBarButtonItem(title: title, primaryAction: UIAction { [weak self] _ in self?.cancel() })
    }

    private func prepareTable() {
        tableView.dataSource = self
        tableView.delegate = self
        tableView.keyboardDismissMode = .interactive
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: cellID)
    }

    private func prepareNote() {
        noteField.placeholder = words("Notiz hinzufügen (optional)", "Add a note (optional)")
        noteField.font = .preferredFont(forTextStyle: .body)
        noteField.adjustsFontForContentSizeCategory = true
        noteField.returnKeyType = .done
        noteField.clearButtonMode = .whileEditing
        noteField.addAction(UIAction { [weak self] _ in self?.choice.note = self?.noteField.text ?? "" }, for: .editingChanged)
        noteField.addAction(UIAction { [weak self] _ in self?.noteField.resignFirstResponder() }, for: .editingDidEndOnExit)
        noteCell.selectionStyle = .none
        noteField.translatesAutoresizingMaskIntoConstraints = false
        noteCell.contentView.addSubview(noteField)
        let margins = noteCell.contentView.layoutMarginsGuide
        NSLayoutConstraint.activate([
            noteField.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            noteField.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
            noteField.topAnchor.constraint(equalTo: margins.topAnchor),
            noteField.bottomAnchor.constraint(equalTo: margins.bottomAnchor),
            noteField.heightAnchor.constraint(greaterThanOrEqualToConstant: minimumNoteHeight),
        ])
    }

    private func prepareSaveButton() {
        saveButton.configuration?.buttonSize = .large
        saveButton.configuration?.baseBackgroundColor = accent
        saveButton.configuration?.baseForegroundColor = .white
        saveButton.configuration?.cornerStyle = .large
        saveButton.configuration?.titleLineBreakMode = .byTruncatingTail
        saveButton.addAction(UIAction { [weak self] _ in self?.save() }, for: .primaryActionTriggered)
        buttonBar.backgroundColor = .systemGroupedBackground
        buttonBar.addSubview(saveButton)
    }

    private func prepareStatus() {
        statusStack.axis = .vertical
        statusStack.alignment = .center
        statusStack.spacing = 12
        statusIcon.preferredSymbolConfiguration = UIImage.SymbolConfiguration(pointSize: statusIconSize)
        statusTitle.font = .preferredFont(forTextStyle: .title3)
        statusDetail.font = .preferredFont(forTextStyle: .body)
        statusDetail.textColor = .secondaryLabel
        for label in [statusTitle, statusDetail] {
            label.numberOfLines = 0
            label.textAlignment = .center
            label.adjustsFontForContentSizeCategory = true
        }
        for part in [spinner, statusIcon, statusTitle, statusDetail] as [UIView] { statusStack.addArrangedSubview(part) }
    }

    private func layout() {
        for part in [tableView, buttonBar, saveButton, statusStack] as [UIView] {
            part.translatesAutoresizingMaskIntoConstraints = false
        }
        for part in [tableView, buttonBar, statusStack] as [UIView] { view.addSubview(part) }
        NSLayoutConstraint.activate(frameConstraints() + buttonConstraints() + statusConstraints())
    }

    private func frameConstraints() -> [NSLayoutConstraint] {
        [
            tableView.topAnchor.constraint(equalTo: view.topAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: buttonBar.topAnchor),
            buttonBar.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            buttonBar.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            buttonBar.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor),
        ]
    }

    private func buttonConstraints() -> [NSLayoutConstraint] {
        let margins = tableView.layoutMarginsGuide
        return [
            saveButton.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            saveButton.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
            saveButton.topAnchor.constraint(equalTo: buttonBar.topAnchor, constant: buttonInset),
            saveButton.bottomAnchor.constraint(equalTo: buttonBar.bottomAnchor, constant: -buttonInset),
        ]
    }

    private func statusConstraints() -> [NSLayoutConstraint] {
        let margins = view.layoutMarginsGuide
        return [
            statusStack.centerYAnchor.constraint(equalTo: tableView.centerYAnchor),
            statusStack.leadingAnchor.constraint(equalTo: margins.leadingAnchor),
            statusStack.trailingAnchor.constraint(equalTo: margins.trailingAnchor),
        ]
    }

    private func show(_ shared: Shared, catalog: PlaceCatalog) {
        self.shared = shared
        self.catalog = catalog
        suggestions = suggestedPlaces(for: shared.kind, in: catalog)
        choice = ShareChoice.initial(for: shared, suggestions: suggestions)
        tableView.reloadData()
        updateSaveButton()
        tableView.isHidden = false
        buttonBar.isHidden = false
        statusStack.isHidden = true
        spinner.stopAnimating()
    }

    private func showStatus(symbol: String?, color: UIColor, title: String, detail: String) {
        tableView.isHidden = true
        buttonBar.isHidden = true
        statusStack.isHidden = false
        spinner.isHidden = symbol != nil
        if symbol == nil { spinner.startAnimating() } else { spinner.stopAnimating() }
        statusIcon.isHidden = symbol == nil
        statusIcon.image = symbol.flatMap { UIImage(systemName: $0) }
        statusIcon.tintColor = color
        statusTitle.text = title
        statusDetail.text = detail
        statusDetail.isHidden = detail.isEmpty
    }

    private func fail(_ error: Error) {
        showStatus(symbol: "exclamationmark.triangle.fill", color: .systemOrange,
                   title: words("Nicht gespeichert", "Not saved"), detail: ShareStore.message(for: error))
        setCloseTitle(words("Schließen", "Close"))
        UINotificationFeedbackGenerator().notificationOccurred(.error)
    }

    private var placeTitle: String { catalog.label(for: choice.place).title }

    private func updateSaveButton() {
        saveButton.configuration?.title = words("In „\(placeTitle)“ sichern", "Save to \(placeTitle)")
    }

    private func save() {
        guard let shared else { return }
        view.endEditing(true)
        setBusy(true)
        let choice = choice
        Task.detached(priority: .userInitiated) {
            let result = Result { try ShareStore.save(shared, choice: choice) }
            await MainActor.run { self.finish(result) }
        }
    }

    private func setBusy(_ busy: Bool) {
        saveButton.configuration?.showsActivityIndicator = busy
        saveButton.isEnabled = !busy
        tableView.isUserInteractionEnabled = !busy
        navigationItem.leftBarButtonItem?.isEnabled = !busy
    }

    private func finish(_ result: Result<Void, Error>) {
        setBusy(false)
        switch result {
        case .success: succeed()
        case .failure(let error): warn(error)
        }
    }

    private func succeed() {
        rememberChoice()
        showStatus(symbol: "checkmark.circle.fill", color: .systemGreen,
                   title: words("In „\(placeTitle)“ gesichert", "Saved to \(placeTitle)"),
                   detail: words("Kladde legt es beim nächsten Öffnen dort ab.",
                                 "Kladde files it there the next time you open it."))
        navigationItem.leftBarButtonItem = nil
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        Task { @MainActor in
            try? await Task.sleep(for: closeDelay)
            host?.complete()
        }
    }

    private func rememberChoice() {
        guard let shared else { return }
        PlaceMemory.remember(choice.place, for: shared.kind)
        if case .page = shared, choice.place.takesClipModes { ClipMode.remember(choice.mode) }
    }

    private func warn(_ error: Error) {
        let alert = UIAlertController(title: words("Nicht gespeichert", "Not saved"),
                                      message: ShareStore.message(for: error), preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        present(alert, animated: true)
        UINotificationFeedbackGenerator().notificationOccurred(.error)
    }

    private func cancel() {
        LeftCopies.remove(shared)
        host?.cancel()
    }

    private var sections: [Section] {
        guard let shared else { return [] }
        guard case .page = shared else { return [.preview, .place] }
        return choice.place.takesClipModes ? [.preview, .place, .content, .note] : [.preview, .place, .note]
    }

    private var placeRows: [Place] {
        suggestions.contains(choice.place) ? suggestions : [choice.place] + suggestions.prefix(maxSuggestions - 1)
    }

    private var modes: [ClipMode] {
        guard case .page(let page) = shared else { return [] }
        return ClipMode.available(for: page)
    }

    private var footer: String {
        var lines = [words("Kladde legt es beim nächsten Öffnen dort ab.", "Kladde files it there the next time you open it.")]
        if choice.place.namesDatabaseInSettings {
            lines.append(words("Die Zieldatenbank wählst du in Kladde unter Einstellungen › Ablage.",
                               "Pick the target database in Kladde under Settings › Destinations."))
        }
        if !catalog.isKnown {
            lines.append(words("Öffne Kladde einmal, damit hier alle Seiten, Datenbanken und Ordner zur Wahl stehen.",
                               "Open Kladde once to choose from all pages, databases and folders here."))
        }
        return lines.joined(separator: " ")
    }

    private func choose(_ place: Place) {
        guard place != choice.place else { return }
        choice.place = place
        reloadChoices()
    }

    private func choose(_ mode: ClipMode) {
        guard mode != choice.mode else { return }
        choice.mode = mode
        reloadChoices()
    }

    private func reloadChoices() {
        UIView.transition(with: tableView, duration: reloadDuration, options: .transitionCrossDissolve) {
            self.tableView.reloadData()
        }
        updateSaveButton()
    }

    private func openPicker() {
        guard let shared else { return }
        let picker = PlacePicker(catalog: catalog, content: shared.kind, chosen: choice.place) { [weak self] place in
            self?.choose(place)
            self?.navigationController?.popViewController(animated: true)
        }
        navigationController?.pushViewController(picker, animated: true)
    }

    private func previewCell(at indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: cellID, for: indexPath)
        guard let shared else { return cell }
        let preview = Preview(shared)
        var content = UIListContentConfiguration.subtitleCell()
        content.text = preview.title
        content.textProperties.font = .preferredFont(forTextStyle: .headline)
        content.textProperties.numberOfLines = 3
        content.secondaryText = preview.detail
        content.secondaryTextProperties.color = .secondaryLabel
        content.image = UIImage(systemName: preview.symbol)
        content.imageProperties.tintColor = .secondaryLabel
        content.textToSecondaryTextVerticalPadding = rowPadding
        cell.contentConfiguration = content
        cell.accessoryType = .none
        cell.selectionStyle = .none
        cell.accessibilityTraits = .staticText
        return cell
    }

    private func optionCell(_ content: UIListContentConfiguration, selected: Bool,
                            at indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: cellID, for: indexPath)
        cell.contentConfiguration = content
        cell.accessoryType = selected ? .checkmark : .none
        cell.selectionStyle = .default
        cell.accessibilityTraits = selected ? [.button, .selected] : .button
        return cell
    }

    private func moreCell(at indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: cellID, for: indexPath)
        var content = UIListContentConfiguration.cell()
        content.text = words("Anderer Ort …", "Other place…")
        content.textProperties.color = accentTint
        content.image = UIImage(systemName: "magnifyingglass")
        cell.contentConfiguration = content
        cell.accessoryType = .disclosureIndicator
        cell.selectionStyle = .default
        cell.accessibilityTraits = .button
        return cell
    }

    private func placeCell(_ place: Place, at indexPath: IndexPath) -> UITableViewCell {
        optionCell(placeContent(catalog.label(for: place)), selected: place == choice.place, at: indexPath)
    }

    private func modeCell(_ mode: ClipMode, at indexPath: IndexPath) -> UITableViewCell {
        let option = Option(title: mode.label, detail: mode.detail(appending: choice.place.appends), symbol: mode.symbol)
        return optionCell(optionContent(option), selected: mode == choice.mode, at: indexPath)
    }
}

extension ShareForm: UITableViewDataSource, UITableViewDelegate {
    func numberOfSections(in tableView: UITableView) -> Int {
        sections.count
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        switch sections[section] {
        case .preview, .note: 1
        case .place: placeRows.count + 1
        case .content: modes.count
        }
    }

    func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        switch sections[section] {
        case .preview: nil
        case .place: words("Ablegen in", "Save to")
        case .content: words("Was gespeichert wird", "What gets saved")
        case .note: words("Notiz", "Note")
        }
    }

    func tableView(_ tableView: UITableView, titleForFooterInSection section: Int) -> String? {
        sections[section] == .place ? footer : nil
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        switch sections[indexPath.section] {
        case .preview: previewCell(at: indexPath)
        case .place where indexPath.row == placeRows.count: moreCell(at: indexPath)
        case .place: placeCell(placeRows[indexPath.row], at: indexPath)
        case .content: modeCell(modes[indexPath.row], at: indexPath)
        case .note: noteCell
        }
    }

    func tableView(_ tableView: UITableView, shouldHighlightRowAt indexPath: IndexPath) -> Bool {
        switch sections[indexPath.section] {
        case .preview, .note: false
        case .place, .content: true
        }
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        switch sections[indexPath.section] {
        case .place where indexPath.row == placeRows.count: openPicker()
        case .place: choose(placeRows[indexPath.row])
        case .content: choose(modes[indexPath.row])
        case .preview, .note: break
        }
    }
}

private enum PickNode: Hashable {
    case book(UUID)
    case quickNotes(UUID?)
    case webClips(UUID?)
    case node(UUID)
    case drive(UUID)
    case driveInbox
}

private struct PickRow {
    let place: Place
    var depth = 0
    var node: PickNode?
    var expandable = false
    var expanded = false
}

private struct PickSection {
    let title: String
    let rows: [PickRow]
}

private let indentStep: CGFloat = 18
private let disclosureSize: CGFloat = 44

final class PlacePicker: UIViewController {
    private let catalog: PlaceCatalog
    private let content: ContentKind
    private let chosen: Place
    private let picked: (Place) -> Void
    private let recents: [Place]
    private let tableView = UITableView(frame: .zero, style: .insetGrouped)
    private let search = UISearchController(searchResultsController: nil)
    private var expanded: Set<PickNode> = []
    private var query = ""
    private var sections: [PickSection] = []

    init(catalog: PlaceCatalog, content: ContentKind, chosen: Place, picked: @escaping (Place) -> Void) {
        self.catalog = catalog
        self.content = content
        self.chosen = chosen
        self.picked = picked
        recents = Array(PlaceMemory.recent(for: content, in: catalog).all.prefix(maxRecentRows))
        super.init(nibName: nil, bundle: nil)
        expanded = initiallyExpanded()
    }

    required init?(coder: NSCoder) { nil }

    override func viewDidLoad() {
        super.viewDidLoad()
        navigationItem.title = words("Ort wählen", "Choose a place")
        view.backgroundColor = .systemGroupedBackground
        prepareSearch()
        prepareTable()
        rebuild()
    }

    private func prepareSearch() {
        search.searchResultsUpdater = self
        search.obscuresBackgroundDuringPresentation = false
        search.hidesNavigationBarDuringPresentation = false
        search.searchBar.placeholder = words("Seiten, Datenbanken, Ordner", "Pages, databases, folders")
        navigationItem.searchController = search
        navigationItem.hidesSearchBarWhenScrolling = false
        definesPresentationContext = true
    }

    private func prepareTable() {
        tableView.dataSource = self
        tableView.delegate = self
        tableView.keyboardDismissMode = .onDrag
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: cellID)
        tableView.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(tableView)
        NSLayoutConstraint.activate([
            tableView.topAnchor.constraint(equalTo: view.topAnchor),
            tableView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            tableView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            tableView.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
    }

    private func initiallyExpanded() -> Set<PickNode> {
        var open: Set<PickNode> = []
        if catalog.books.count == 1, let book = catalog.books.first { open.insert(.book(book.id)) }
        guard let node = catalog.node(chosen.id) else { return open }
        open.insert(node.space == catalog.drive ? .drive(node.space) : .book(node.space))
        catalog.ancestors(of: node).forEach { open.insert(.node($0.id)) }
        return open
    }

    private func rebuild() {
        sections = query.isEmpty ? browsingSections() : [foundSection()]
        tableView.reloadData()
    }

    private func browsingSections() -> [PickSection] {
        var built: [PickSection] = []
        let recent = recents.map { PickRow(place: $0) }
        if !recent.isEmpty { built.append(PickSection(title: words("Zuletzt verwendet", "Recently used"), rows: recent)) }
        let edited = editedRows()
        if !edited.isEmpty { built.append(PickSection(title: words("Zuletzt bearbeitet", "Recently edited"), rows: edited)) }
        built.append(PickSection(title: words("Notizbücher", "Notebooks"), rows: notebookRows()))
        if content == .files, !catalog.driveOff {
            built.append(PickSection(title: "Drive", rows: driveRows()))
        }
        return built.filter { !$0.rows.isEmpty }
    }

    private func editedRows() -> [PickRow] {
        guard recents.count < fewRecents else { return [] }
        let places = catalog.recentlyEdited(maxEditedRows).map(catalog.place(of:))
        return places.filter { !recents.contains($0) && $0.takes(content) }.map { PickRow(place: $0) }
    }

    private func notebookRows() -> [PickRow] {
        guard catalog.isKnown, !catalog.books.isEmpty else { return virtualRows(space: nil, depth: 0) }
        return catalog.books.flatMap { book -> [PickRow] in
            let node = PickNode.book(book.id)
            let row = PickRow(place: Place(.notebook, space: book.id), node: node, expandable: true,
                              expanded: expanded.contains(node))
            guard row.expanded else { return [row] }
            return [row] + virtualRows(space: book.id, depth: 1) + nodeRows(of: book.id, depth: 1)
        }
    }

    private func virtualRows(space: UUID?, depth: Int) -> [PickRow] {
        var rows = [PickRow(place: Place(.quickNotes, space: space), depth: depth)]
        if content == .page { rows.append(PickRow(place: Place(.webClips, space: space), depth: depth)) }
        return rows
    }

    private func nodeRows(of owner: UUID, depth: Int) -> [PickRow] {
        guard depth <= maxDepth else { return [] }
        return catalog.children(of: owner).flatMap { child -> [PickRow] in
            let node = PickNode.node(child.id)
            let row = PickRow(place: catalog.place(of: child), depth: depth, node: node,
                              expandable: catalog.hasChildren(child.id), expanded: expanded.contains(node))
            return row.expanded ? [row] + nodeRows(of: child.id, depth: depth + 1) : [row]
        }
    }

    private func driveRows() -> [PickRow] {
        let inbox = PickRow(place: Place(.driveInbox))
        guard let drive = catalog.drive else { return [inbox] }
        let node = PickNode.drive(drive)
        let root = PickRow(place: Place(.folder, space: drive, id: drive), node: node,
                           expandable: catalog.hasChildren(drive), expanded: expanded.contains(node))
        return [inbox, root] + (root.expanded ? nodeRows(of: drive, depth: 1) : [])
    }

    private func foundSection() -> PickSection {
        let books = catalog.books.filter { folded($0.title).contains(folded(query)) }
            .map { Place(.notebook, space: $0.id) }
        let nodes = catalog.search(query).map(catalog.place(of:))
        let rows = (books + nodes).filter { $0.takes(content) }.map { PickRow(place: $0) }
        return PickSection(title: rows.isEmpty ? words("Keine Treffer", "No results") : words("Treffer", "Results"),
                           rows: rows)
    }

    private func toggle(_ node: PickNode) {
        if expanded.contains(node) { expanded.remove(node) } else { expanded.insert(node) }
        rebuild()
    }

    private func disclosure(for row: PickRow) -> UIView? {
        guard row.expandable, let node = row.node else { return nil }
        let symbol = row.expanded ? "chevron.down" : "chevron.right"
        let button = UIButton(type: .system)
        button.setImage(UIImage(systemName: symbol), for: .normal)
        button.tintColor = .tertiaryLabel
        button.frame = CGRect(x: 0, y: 0, width: disclosureSize, height: disclosureSize)
        button.accessibilityLabel = row.expanded ? words("Zuklappen", "Collapse") : words("Aufklappen", "Expand")
        button.addAction(UIAction { [weak self] _ in self?.toggle(node) }, for: .primaryActionTriggered)
        return button
    }

    private func cell(for row: PickRow, at indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: cellID, for: indexPath)
        let selected = row.place == chosen
        var configuration = placeContent(catalog.label(for: row.place, inTree: row.depth > 0))
        configuration.directionalLayoutMargins.leading += CGFloat(row.depth) * indentStep
        if selected { configuration.textProperties.color = accentTint }
        cell.contentConfiguration = configuration
        cell.accessoryView = disclosure(for: row)
        cell.accessoryType = selected && !row.expandable ? .checkmark : .none
        cell.accessibilityTraits = selected ? [.button, .selected] : .button
        return cell
    }
}

extension PlacePicker: UITableViewDataSource, UITableViewDelegate, UISearchResultsUpdating {
    func numberOfSections(in tableView: UITableView) -> Int {
        sections.count
    }

    func tableView(_ tableView: UITableView, numberOfRowsInSection section: Int) -> Int {
        sections[section].rows.count
    }

    func tableView(_ tableView: UITableView, titleForHeaderInSection section: Int) -> String? {
        sections[section].title
    }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        cell(for: sections[indexPath.section].rows[indexPath.row], at: indexPath)
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        let place = sections[indexPath.section].rows[indexPath.row].place
        search.isActive = false
        picked(place)
    }

    func updateSearchResults(for searchController: UISearchController) {
        let next = searchController.searchBar.text ?? ""
        guard next != query else { return }
        query = next
        rebuild()
    }
}
