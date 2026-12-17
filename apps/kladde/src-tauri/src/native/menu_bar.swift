import AppKit

typealias MenuBarChosen = @convention(c) (Int32) -> Void
typealias MenuBarTransfers = @convention(c) () -> Int32

private let menuBarGlyph = """
<svg xmlns="http://www.w3.org/2000/svg" viewBox="60 88 360 360"><path fill-rule="evenodd" d="M154 104h182a33 33 0 0 1 33 33v239H165a30 30 0 0 0 0 40h202v15H156a46 46 0 0 1-46-46V148a44 44 0 0 1 44-44ZM172 104h30v272h-30ZM226 176h98v30h-98ZM226 232h73v30h-73Z"/></svg>
"""
private let menuBarGlyphSide: CGFloat = 18
private let menuBarFallbackSymbol = "book.closed.fill"
private let menuBarPosition = "KladdeDrive"
private let menuBarWork = "Drive sync"

private struct MenuBarLabels: Decodable {
    let open: String
    let reveal: String
    let quit: String
    let idle: String
    let transferring: String
    let paused: String
}

private enum MenuBarAction: Int {
    case open = 1
    case reveal = 2
    case quit = 3
}

private enum MenuBarTransferState: Int32 {
    case transferring = 1
    case paused = 2
}

private final class MenuBar: NSObject, NSMenuDelegate {
    static let shared = MenuBar()

    private var item: NSStatusItem?
    private var work: NSObjectProtocol?
    private var labels: MenuBarLabels?
    private var chosen: MenuBarChosen?
    private var transfers: MenuBarTransfers?

    func show(_ labels: MenuBarLabels, chosen: MenuBarChosen, transfers: MenuBarTransfers) {
        self.labels = labels
        self.chosen = chosen
        self.transfers = transfers
        if item == nil { item = added() }
        if work == nil { work = ProcessInfo.processInfo.beginActivity(options: .userInitiatedAllowingIdleSystemSleep, reason: menuBarWork) }
    }

    func hide() {
        if let item { NSStatusBar.system.removeStatusItem(item) }
        if let work { ProcessInfo.processInfo.endActivity(work) }
        item = nil
        work = nil
    }

    private func glyph() -> NSImage? {
        let image = NSImage(data: Data(menuBarGlyph.utf8))
            ?? NSImage(systemSymbolName: menuBarFallbackSymbol, accessibilityDescription: nil)
        image?.size = NSSize(width: menuBarGlyphSide, height: menuBarGlyphSide)
        image?.isTemplate = true
        return image
    }

    private func added() -> NSStatusItem {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.squareLength)
        let name = Bundle.main.object(forInfoDictionaryKey: "CFBundleName") as? String
        item.autosaveName = menuBarPosition
        item.button?.image = glyph()
        item.button?.setAccessibilityLabel(name)
        item.button?.toolTip = name
        let menu = NSMenu()
        menu.delegate = self
        item.menu = menu
        return item
    }

    private func stateTitle(_ labels: MenuBarLabels) -> String {
        switch MenuBarTransferState(rawValue: transfers?() ?? 0) {
        case .transferring: return labels.transferring
        case .paused: return labels.paused
        case nil: return labels.idle
        }
    }

    private func state(_ labels: MenuBarLabels) -> NSMenuItem {
        let entry = NSMenuItem(title: stateTitle(labels), action: nil, keyEquivalent: "")
        entry.isEnabled = false
        return entry
    }

    private func entry(_ title: String, _ action: MenuBarAction) -> NSMenuItem {
        let entry = NSMenuItem(title: title, action: #selector(picked(_:)), keyEquivalent: "")
        entry.target = self
        entry.tag = action.rawValue
        return entry
    }

    func menuNeedsUpdate(_ menu: NSMenu) {
        guard let labels else { return }
        menu.removeAllItems()
        menu.addItem(state(labels))
        menu.addItem(.separator())
        menu.addItem(entry(labels.open, .open))
        menu.addItem(entry(labels.reveal, .reveal))
        menu.addItem(.separator())
        menu.addItem(entry(labels.quit, .quit))
    }

    @objc private func picked(_ sender: NSMenuItem) {
        chosen?(Int32(sender.tag))
    }
}

@_cdecl("kladde_menu_bar_show")
func menuBarShow(_ labels: UnsafePointer<CChar>?, _ chosen: MenuBarChosen, _ transfers: MenuBarTransfers) {
    guard let labels, let decoded = try? JSONDecoder().decode(MenuBarLabels.self, from: Data(String(cString: labels).utf8)) else { return }
    DispatchQueue.main.async { MenuBar.shared.show(decoded, chosen: chosen, transfers: transfers) }
}

@_cdecl("kladde_menu_bar_hide")
func menuBarHide() {
    DispatchQueue.main.async { MenuBar.shared.hide() }
}
