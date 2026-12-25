import QuickLook
import UIKit
import WebKit

public typealias ChromeNotice = @convention(c) (UnsafePointer<CChar>) -> Void

private enum Measure {
    static let side: CGFloat = 16
    static let barHeight: CGFloat = 62
    static let compactBar: CGFloat = 76
    static let barLift: CGFloat = 12
    static let barInset: CGFloat = 4
    static let gap: CGFloat = 10
    static let merge: CGFloat = 14
    static let control: CGFloat = 44
    static let topInset: CGFloat = 4
    static let symbol: CGFloat = 17
    static let tabSymbol: CGFloat = 18
    static let tabTitle: CGFloat = 10
    static let tabTitleMax: CGFloat = 13
    static let selectionAlpha: CGFloat = 0.1
    static let lensDelay = 0.12
    static let lensScale: CGFloat = 1.22
    static let lensStiffness: CGFloat = 500
    static let lensDamping: CGFloat = 36
    static let lensStretch: CGFloat = 0.2
    static let lensSquash: CGFloat = 0.5
    static let stretchSpeed: CGFloat = 1400
    static let rubberBand: CGFloat = 0.2
    static let longestFrame: CGFloat = 1.0 / 30
    static let lowestFrameRate: Float = 60
    static let frameRate: Float = 120
    static let hoverScale: CGFloat = 1.12
    static let fade = 0.2
    static let spring = 0.4
    static let bounce: CGFloat = 0.18
    static let contentPrefix = "WKContent"
    static let quietClass = "KladdeQuietContentView"
    static let screens = 6
    static let swipeEdge: CGFloat = 24
    static let parallax: CGFloat = 0.3
    static let dimming: CGFloat = 0.1
    static let edgeShadow: Float = 0.18
    static let edgeShadowRadius: CGFloat = 12
    static let commitShare: CGFloat = 0.4
    static let flick: CGFloat = 1.2
    static let maxSpring: CGFloat = 20
    static let swipeSeconds = 0.36
    static let revealDelay = 0.2
    static let revealLimit = 1.5
    static let driveTitle = "Drive"
}

private enum Palette {
    static let accent = UIColor(red: 0x90 / 255.0, green: 0x65 / 255.0, blue: 0xB0 / 255.0, alpha: 1)
    static let darkAccent = UIColor(red: 0xB4 / 255.0, green: 0x8F / 255.0, blue: 0xDB / 255.0, alpha: 1)
    static let tint = UIColor { $0.userInterfaceStyle == .dark ? darkAccent : accent }
}

private struct ChromeState: Decodable, Equatable {
    struct Labels: Decodable, Equatable {
        let home: String
        let pages: String
        let search: String
        let ai: String
        let add: String
        let back: String
        let favorite: String
        let more: String
        let settings: String
        let drive: String
    }

    struct MenuItem: Decodable, Equatable {
        let id: String
        let title: String
        let symbol: String
        let group: Int
        let checked: Bool?
        let destructive: Bool?
        let disabled: Bool?
        let subtitle: String?
    }

    struct Menus: Decodable, Equatable {
        let add: [MenuItem]
        let page: [MenuItem]
        let tool: [MenuItem]
    }

    let bar: Bool
    let tab: String
    let top: String
    let favorite: Bool
    let dark: Bool?
    let view: String?
    let behind: String?
    let ai: Bool
    let compact: Bool
    let wide: Bool
    let menus: Menus
    let labels: Labels
}

@MainActor
private final class Swipe {
    let cover = UIView()
    let leaving: UIView
    let arriving: UIView
    let shade = UIView()
    let from: String?
    var settling = false
    var waiting = false
    var revealing = false

    init(leaving: UIView, arriving: UIView, from: String?) {
        self.leaving = leaving
        self.arriving = arriving
        self.from = from
    }

    func place(_ progress: CGFloat) {
        let width = cover.bounds.width
        leaving.transform = CGAffineTransform(translationX: width * progress, y: 0)
        arriving.transform = CGAffineTransform(translationX: -width * Measure.parallax * (1 - progress), y: 0)
        shade.alpha = Measure.dimming * (1 - progress)
    }
}

private struct Spring {
    var value: CGFloat
    var speed: CGFloat = 0

    mutating func step(toward target: CGFloat, by seconds: CGFloat) {
        let pull = Measure.lensStiffness * (target - value) - Measure.lensDamping * speed
        speed += pull * seconds
        value += speed * seconds
    }
}

private struct TabItem {
    let action: String
    let symbol: String
    let selectable: Bool
}

private let tabItems = [
    TabItem(action: "home", symbol: "house", selectable: true),
    TabItem(action: "pages", symbol: "doc.text", selectable: true),
    TabItem(action: "drive", symbol: "folder", selectable: true),
    TabItem(action: "search", symbol: "magnifyingglass", selectable: false),
    TabItem(action: "ai", symbol: "sparkles", selectable: false),
]

private final class PassthroughGlass: UIVisualEffectView {
    override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
        let hit = super.hitTest(point, with: event)
        return hit === self || hit === contentView ? nil : hit
    }
}

@MainActor
private final class Chrome: NSObject {
    static let shared = Chrome()
    private var notice: ChromeNotice?
    private var state: ChromeState?
    private var waiting: ChromeState?
    private var keyboardOpen = false
    private var compact = false
    private var stretchPin: NSLayoutConstraint?
    private var compactPin: NSLayoutConstraint?
    private var glidePress: UILongPressGestureRecognizer?
    private weak var host: UIView?
    private weak var web: WKWebView?
    private var documentPin: NSKeyValueObservation?
    private var screens: [String: UIView] = [:]
    private var screenOrder: [String] = []
    private var swipe: Swipe?
    private var shareWindow: UIWindow?
    private var looking: LookedFile?
    private let cluster = PassthroughGlass()
    private let bar = UIVisualEffectView()
    private let barGlass = Chrome.glass()
    private let selection = UIView()
    private var selectionPins: [NSLayoutConstraint] = []
    private let lens = UIVisualEffectView()
    private let lensGlass = UIGlassEffect(style: .clear)
    private var lensLink: CADisplayLink?
    private var lensSpring = Spring(value: 0)
    private var lensTarget: CGFloat = 0
    private var hovered: Int?
    private let tabs = UIStackView()
    private var tabButtons: [String: UIButton] = [:]
    private let addButton = UIButton(type: .system)
    private let backButton = UIButton(type: .system)
    private let pageGroup = UIVisualEffectView()
    private let pageGlass = Chrome.glass()
    private let favoriteButton = UIButton(type: .system)
    private let moreButton = UIButton(type: .system)
    private let settingsButton = UIButton(type: .system)
    private let trailing = UIStackView()
    private let toolBar = UIVisualEffectView()
    private let toolGlass = Chrome.glass()
    private let toolStack = UIStackView()
    private var shownTools: [ChromeState.MenuItem] = []
    private let selectionFeedback = UISelectionFeedbackGenerator()
    private let tapFeedback = UIImpactFeedbackGenerator(style: .light)

    private static func glass() -> UIGlassEffect {
        let glass = UIGlassEffect(style: .regular)
        glass.isInteractive = true
        return glass
    }

    private override init() {
        super.init()
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(becameActive),
            name: UIApplication.didBecomeActiveNotification,
            object: nil
        )
    }

    func apply(_ next: ChromeState, _ notice: ChromeNotice) {
        self.notice = notice
        guard install() else {
            waiting = next
            return
        }
        waiting = nil
        guard next != state else { return }
        state = next
        refresh()
        if let swipe, swipe.waiting, next.view != swipe.from { reveal(swipe) }
    }

    private var window: UIWindow? {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let windows = scenes.flatMap(\.windows)
        return windows.first(where: \.isKeyWindow) ?? windows.first
    }

    private func install() -> Bool {
        if host != nil { return true }
        guard let view = window?.rootViewController?.view else { return false }
        host = view
        window?.tintColor = Palette.tint
        calm(view)
        buildBar(in: view)
        buildTools(in: view)
        buildTop(in: view)
        buildSwipe(in: view)
        let center = NotificationCenter.default
        center.addObserver(self, selector: #selector(keyboardShown), name: UIResponder.keyboardWillShowNotification, object: nil)
        center.addObserver(self, selector: #selector(keyboardHidden), name: UIResponder.keyboardWillHideNotification, object: nil)
        center.addObserver(self, selector: #selector(textSizeChanged), name: UIContentSizeCategory.didChangeNotification, object: nil)
        return true
    }

    private func calm(_ view: UIView) {
        if let web = view as? WKWebView {
            self.web = web
            web.scrollView.bounces = false
            web.scrollView.alwaysBounceVertical = false
            web.scrollView.contentInsetAdjustmentBehavior = .never
            web.allowsLinkPreview = false
            quietKeyboard(web)
            pinDocument(web.scrollView)
        }
        view.subviews.forEach(calm)
    }

    private func pinDocument(_ scroll: UIScrollView) {
        documentPin = scroll.observe(\.contentOffset) { scroll, _ in
            MainActor.assumeIsolated {
                guard scroll.zoomScale <= scroll.minimumZoomScale, scroll.contentOffset != .zero else { return }
                scroll.contentOffset = .zero
            }
        }
    }

    private func quietKeyboard(_ web: WKWebView) {
        let content = web.scrollView.subviews.first { NSStringFromClass(type(of: $0)).hasPrefix(Measure.contentPrefix) }
        guard let content, let base = object_getClass(content) else { return }
        let name = Measure.quietClass
        if let known = NSClassFromString(name) {
            object_setClass(content, known)
            return
        }
        guard let quiet = objc_allocateClassPair(base, name, 0) else { return }
        let none: @convention(block) (AnyObject) -> UIView? = { _ in nil }
        let getter = #selector(getter: UIResponder.inputAccessoryView)
        class_addMethod(quiet, getter, imp_implementationWithBlock(none), "@@:")
        objc_registerClassPair(quiet)
        object_setClass(content, quiet)
    }

    private func buildBar(in view: UIView) {
        let container = UIGlassContainerEffect()
        container.spacing = Measure.merge
        cluster.effect = container
        cluster.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(cluster)
        bar.effect = barGlass
        bar.cornerConfiguration = .capsule()
        bar.translatesAutoresizingMaskIntoConstraints = false
        selection.isUserInteractionEnabled = false
        selection.backgroundColor = UIColor.label.withAlphaComponent(Measure.selectionAlpha)
        selection.cornerConfiguration = .capsule()
        selection.translatesAutoresizingMaskIntoConstraints = false
        bar.contentView.addSubview(selection)
        tabs.axis = .horizontal
        tabs.distribution = .fillEqually
        tabs.translatesAutoresizingMaskIntoConstraints = false
        for item in tabItems {
            let button = UIButton(type: .system)
            button.addAction(UIAction { [weak self] _ in self?.pick(item) }, for: .touchUpInside)
            tabButtons[item.action] = button
            tabs.addArrangedSubview(button)
        }
        bar.contentView.addSubview(tabs)
        cluster.contentView.addSubview(bar)
        addButton.translatesAutoresizingMaskIntoConstraints = false
        addButton.configuration = round("plus", prominent: true)
        addButton.addAction(UIAction { [weak self] _ in self?.create() }, for: .touchUpInside)
        cluster.contentView.addSubview(addButton)
        buildLens(in: view)
        let resting = bar.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor, constant: Measure.barLift)
        resting.priority = .defaultHigh
        let stretch = addButton.leadingAnchor.constraint(equalTo: bar.trailingAnchor, constant: Measure.gap)
        stretchPin = stretch
        compactPin = bar.widthAnchor.constraint(equalToConstant: Measure.compactBar)
        NSLayoutConstraint.activate([
            cluster.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            cluster.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            cluster.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            cluster.topAnchor.constraint(equalTo: bar.topAnchor, constant: -Measure.merge),
            tabs.leadingAnchor.constraint(equalTo: bar.contentView.leadingAnchor, constant: Measure.barInset),
            tabs.trailingAnchor.constraint(equalTo: bar.contentView.trailingAnchor, constant: -Measure.barInset),
            tabs.topAnchor.constraint(equalTo: bar.contentView.topAnchor, constant: Measure.barInset),
            tabs.bottomAnchor.constraint(equalTo: bar.contentView.bottomAnchor, constant: -Measure.barInset),
            bar.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: Measure.side),
            bar.heightAnchor.constraint(equalToConstant: Measure.barHeight),
            bar.bottomAnchor.constraint(lessThanOrEqualTo: view.bottomAnchor, constant: -Measure.barLift),
            resting,
            stretch,
            addButton.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -Measure.side),
            addButton.widthAnchor.constraint(equalToConstant: Measure.barHeight),
            addButton.heightAnchor.constraint(equalToConstant: Measure.barHeight),
            addButton.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
        ])
    }

    private func buildTools(in view: UIView) {
        toolBar.isHidden = true
        toolBar.cornerConfiguration = .capsule()
        toolBar.translatesAutoresizingMaskIntoConstraints = false
        toolStack.axis = .horizontal
        toolStack.distribution = .fillEqually
        toolStack.translatesAutoresizingMaskIntoConstraints = false
        toolBar.contentView.addSubview(toolStack)
        view.addSubview(toolBar)
        NSLayoutConstraint.activate([
            toolBar.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: Measure.side),
            toolBar.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -Measure.side),
            toolBar.heightAnchor.constraint(equalToConstant: Measure.barHeight),
            toolBar.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
            toolStack.leadingAnchor.constraint(equalTo: toolBar.contentView.leadingAnchor, constant: Measure.barInset),
            toolStack.trailingAnchor.constraint(equalTo: toolBar.contentView.trailingAnchor, constant: -Measure.barInset),
            toolStack.topAnchor.constraint(equalTo: toolBar.contentView.topAnchor, constant: Measure.barInset),
            toolStack.bottomAnchor.constraint(equalTo: toolBar.contentView.bottomAnchor, constant: -Measure.barInset),
        ])
    }

    private func fillTools(_ items: [ChromeState.MenuItem]) {
        guard items != shownTools else { return }
        shownTools = items
        toolStack.arrangedSubviews.forEach { $0.removeFromSuperview() }
        for item in items {
            let button = UIButton(type: .system)
            var configuration = UIButton.Configuration.plain()
            let weight = UIImage.SymbolConfiguration(pointSize: Measure.tabSymbol, weight: .medium)
            configuration.image = UIImage(systemName: item.symbol, withConfiguration: weight)
            configuration.baseForegroundColor = item.destructive == true ? .systemRed : .label
            button.configuration = configuration
            button.isEnabled = item.disabled != true
            button.accessibilityLabel = item.title
            button.addAction(UIAction { [weak self] _ in self?.send("tool:" + item.id) }, for: .touchUpInside)
            toolStack.addArrangedSubview(button)
        }
    }

    private var selecting: Bool {
        state?.menus.tool.isEmpty == false
    }

    private func buildLens(in view: UIView) {
        lens.isUserInteractionEnabled = false
        lens.cornerConfiguration = .capsule()
        lens.isHidden = true
        view.addSubview(lens)
        let glide = UILongPressGestureRecognizer(target: self, action: #selector(glide(_:)))
        glide.minimumPressDuration = Measure.lensDelay
        glide.allowableMovement = .greatestFiniteMagnitude
        bar.addGestureRecognizer(glide)
        glidePress = glide
    }

    private func buildTop(in view: UIView) {
        let rounds: [(UIButton, String, String)] = [
            (backButton, "chevron.left", "back"),
            (settingsButton, "gearshape", "settings"),
        ]
        for (button, symbol, action) in rounds {
            button.configuration = round(symbol, prominent: false)
            fix(button, action)
        }
        let grouped: [(UIButton, String, String)] = [
            (favoriteButton, "star", "favorite"),
            (moreButton, "ellipsis", "more"),
        ]
        for (button, symbol, action) in grouped {
            button.configuration = inset(symbol)
            fix(button, action)
        }
        let pair = UIStackView(arrangedSubviews: [favoriteButton, moreButton])
        pair.axis = .horizontal
        pair.translatesAutoresizingMaskIntoConstraints = false
        pageGroup.effect = pageGlass
        pageGroup.cornerConfiguration = .capsule()
        pageGroup.contentView.addSubview(pair)
        trailing.axis = .horizontal
        trailing.spacing = 8
        trailing.translatesAutoresizingMaskIntoConstraints = false
        [pageGroup, settingsButton].forEach(trailing.addArrangedSubview)
        view.addSubview(backButton)
        view.addSubview(trailing)
        let top = view.safeAreaLayoutGuide.topAnchor
        NSLayoutConstraint.activate([
            pair.leadingAnchor.constraint(equalTo: pageGroup.contentView.leadingAnchor),
            pair.trailingAnchor.constraint(equalTo: pageGroup.contentView.trailingAnchor),
            pair.topAnchor.constraint(equalTo: pageGroup.contentView.topAnchor),
            pair.bottomAnchor.constraint(equalTo: pageGroup.contentView.bottomAnchor),
            backButton.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: Measure.side),
            backButton.topAnchor.constraint(equalTo: top, constant: Measure.topInset),
            trailing.trailingAnchor.constraint(equalTo: view.trailingAnchor, constant: -Measure.side),
            trailing.topAnchor.constraint(equalTo: top, constant: Measure.topInset),
        ])
    }

    private func buildSwipe(in view: UIView) {
        let edge = UIPanGestureRecognizer(target: self, action: #selector(swipeBack(_:)))
        edge.maximumNumberOfTouches = 1
        edge.delegate = self
        view.addGestureRecognizer(edge)
    }

    func remember(_ key: String) {
        guard let web, let picture = web.snapshotView(afterScreenUpdates: false) else { return }
        screens[key] = picture
        screenOrder.removeAll { $0 == key }
        screenOrder.append(key)
        while screenOrder.count > Measure.screens {
            screens.removeValue(forKey: screenOrder.removeFirst())
        }
    }

    private func screen(_ key: String?, fitting size: CGSize) -> UIView {
        if let key, let picture = screens[key], picture.bounds.size == size { return picture }
        let plain = UIView()
        plain.backgroundColor = .systemBackground
        return plain
    }

    private func canSwipe(_ gesture: UIPanGestureRecognizer) -> Bool {
        let stacked = state?.top == "page" || (state?.top == "folder" && state?.behind != nil)
        guard let host, swipe == nil, web != nil, stacked, state?.bar == true else { return false }
        let location = gesture.location(in: host)
        let travel = gesture.translation(in: host)
        let start = CGPoint(x: location.x - travel.x, y: location.y - travel.y)
        let velocity = gesture.velocity(in: host)
        let reachable = start.x <= Measure.swipeEdge || (state?.wide == true && !typing)
        return reachable && velocity.x > abs(velocity.y) && !scrolledAside(host.hitTest(start, with: nil))
    }

    private func scrolledAside(_ touched: UIView?) -> Bool {
        var view = touched
        while let current = view, current !== host {
            if let scroll = current as? UIScrollView, scroll.contentOffset.x > 0 { return true }
            view = current.superview
        }
        return false
    }

    @objc private func swipeBack(_ gesture: UIPanGestureRecognizer) {
        guard let host else { return }
        let width = max(host.bounds.width, 1)
        let progress = min(max(gesture.translation(in: host).x / width, 0), 1)
        switch gesture.state {
        case .began: beginSwipe()
        case .changed: swipe?.place(progress)
        case .ended: endSwipe(progress, speed: gesture.velocity(in: host).x / width)
        default: endSwipe(progress, speed: -Measure.flick * 2)
        }
    }

    private func beginSwipe() {
        guard let web, let parent = web.superview, let state,
              let leaving = web.snapshotView(afterScreenUpdates: false) else { return }
        let arriving = screen(state.behind, fitting: web.bounds.size)
        let made = Swipe(leaving: leaving, arriving: arriving, from: state.view)
        made.cover.frame = web.frame
        made.cover.clipsToBounds = true
        made.cover.isUserInteractionEnabled = false
        made.cover.backgroundColor = .systemBackground
        made.shade.backgroundColor = .black
        for part in [arriving, made.shade, leaving] {
            part.frame = made.cover.bounds
            made.cover.addSubview(part)
        }
        leaving.layer.shadowColor = UIColor.black.cgColor
        leaving.layer.shadowOpacity = Measure.edgeShadow
        leaving.layer.shadowRadius = Measure.edgeShadowRadius
        leaving.layer.shadowPath = UIBezierPath(rect: leaving.bounds).cgPath
        parent.insertSubview(made.cover, aboveSubview: web)
        made.place(0)
        swipe = made
    }

    private func endSwipe(_ progress: CGFloat, speed: CGFloat) {
        guard let swipe, !swipe.settling else { return }
        let leave = speed > Measure.flick || (speed > -Measure.flick && progress > Measure.commitShare)
        let remaining = max(leave ? 1 - progress : progress, 0.01)
        let push = min(max((leave ? speed : -speed) / remaining, 0), Measure.maxSpring)
        let timing = UISpringTimingParameters(dampingRatio: 1, initialVelocity: CGVector(dx: push, dy: 0))
        let animator = UIViewPropertyAnimator(duration: Measure.swipeSeconds, timingParameters: timing)
        animator.addAnimations { swipe.place(leave ? 1 : 0) }
        animator.addCompletion { [weak self] _ in
            if leave { self?.awaitArrival(swipe) } else { self?.dismiss(swipe) }
        }
        swipe.settling = true
        if leave { send("back") }
        animator.startAnimation()
    }

    private func awaitArrival(_ swipe: Swipe) {
        if state?.view != swipe.from { return reveal(swipe) }
        swipe.waiting = true
        DispatchQueue.main.asyncAfter(deadline: .now() + Measure.revealLimit) { [weak self] in
            self?.reveal(swipe)
        }
    }

    private func reveal(_ swipe: Swipe) {
        guard self.swipe === swipe, !swipe.revealing else { return }
        swipe.revealing = true
        UIView.animate(withDuration: Measure.fade, delay: Measure.revealDelay, options: [], animations: {
            swipe.cover.alpha = 0
        }, completion: { [weak self] _ in
            self?.dismiss(swipe)
        })
    }

    private func dismiss(_ swipe: Swipe) {
        swipe.cover.removeFromSuperview()
        if self.swipe === swipe { self.swipe = nil }
    }

    private func fix(_ button: UIButton, _ action: String) {
        button.translatesAutoresizingMaskIntoConstraints = false
        button.addAction(UIAction { [weak self] _ in self?.send(action) }, for: .touchUpInside)
        NSLayoutConstraint.activate([
            button.widthAnchor.constraint(equalToConstant: Measure.control),
            button.heightAnchor.constraint(equalToConstant: Measure.control),
        ])
    }

    private func inset(_ symbol: String) -> UIButton.Configuration {
        var configuration = UIButton.Configuration.plain()
        let weight = UIImage.SymbolConfiguration(pointSize: Measure.symbol, weight: .semibold)
        configuration.image = UIImage(systemName: symbol, withConfiguration: weight)
        configuration.baseForegroundColor = .label
        configuration.cornerStyle = .capsule
        return configuration
    }

    private func round(_ symbol: String, prominent: Bool) -> UIButton.Configuration {
        var configuration: UIButton.Configuration = prominent ? .prominentGlass() : .glass()
        let weight = UIImage.SymbolConfiguration(pointSize: Measure.symbol, weight: .semibold)
        configuration.image = UIImage(systemName: symbol, withConfiguration: weight)
        configuration.cornerStyle = .capsule
        return configuration
    }

    private func tab(_ item: TabItem, _ title: String, selected: Bool) -> UIButton.Configuration {
        var configuration = UIButton.Configuration.plain()
        let weight = UIImage.SymbolConfiguration(pointSize: Measure.tabSymbol, weight: .medium)
        let symbol = selected ? item.symbol + ".fill" : item.symbol
        configuration.image = UIImage(systemName: symbol, withConfiguration: weight)
            ?? UIImage(systemName: item.symbol, withConfiguration: weight)
        configuration.imagePlacement = .top
        configuration.imagePadding = 3
        configuration.contentInsets = NSDirectionalEdgeInsets(top: 4, leading: 2, bottom: 4, trailing: 2)
        configuration.title = title
        configuration.titleLineBreakMode = .byTruncatingTail
        let font = UIFontMetrics(forTextStyle: .caption2).scaledFont(
            for: .systemFont(ofSize: Measure.tabTitle, weight: selected ? .semibold : .medium),
            maximumPointSize: Measure.tabTitleMax
        )
        configuration.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { incoming in
            var outgoing = incoming
            outgoing.font = font
            return outgoing
        }
        configuration.baseForegroundColor = selected ? .tintColor : .label
        configuration.background.backgroundColor = .clear
        return configuration
    }

    private func title(_ action: String, _ labels: ChromeState.Labels) -> String {
        switch action {
        case "home": return labels.home
        case "pages": return labels.pages
        case "search": return labels.search
        case "drive": return labels.drive.isEmpty ? Measure.driveTitle : labels.drive
        default: return labels.ai
        }
    }

    private func refresh(animated: Bool = true) {
        guard let state else { return }
        if let dark = state.dark {
            window?.overrideUserInterfaceStyle = dark ? .dark : .light
        } else {
            window?.overrideUserInterfaceStyle = .unspecified
        }
        for item in tabItems {
            guard let button = tabButtons[item.action] else { continue }
            let label = title(item.action, state.labels)
            let selected = item.selectable && item.action == state.tab
            button.configuration = tab(item, label, selected: selected)
            button.accessibilityLabel = label
            button.accessibilityTraits = selected ? [.button, .selected] : .button
            if selected { moveSelection(to: button, animated: animated) }
        }
        addButton.accessibilityLabel = state.labels.add
        backButton.accessibilityLabel = state.labels.back
        favoriteButton.accessibilityLabel = state.labels.favorite
        favoriteButton.accessibilityTraits = state.favorite ? [.button, .selected] : .button
        moreButton.accessibilityLabel = state.labels.more
        settingsButton.accessibilityLabel = state.labels.settings
        let star = UIImage.SymbolConfiguration(pointSize: Measure.symbol, weight: .semibold)
        favoriteButton.configuration?.image = UIImage(systemName: state.favorite ? "star.fill" : "star", withConfiguration: star)
        favoriteButton.configuration?.baseForegroundColor = state.favorite ? .systemYellow : .label
        attach(menu(state.menus.add, named: "add"), to: addButton)
        attach(menu(state.menus.page, named: "page"), to: moreButton)
        fillTools(state.menus.tool)
        foldTabs(state.compact)
        let page = state.top == "page"
        let folder = state.top == "folder"
        let root = state.top == "root"
        favoriteButton.isHidden = folder
        show(backButton, page || (folder && state.behind != nil))
        reveal(pageGroup, pageGlass, page || folder)
        show(settingsButton, root)
        showBar()
    }

    private func menu(_ items: [ChromeState.MenuItem], named name: String) -> UIMenu? {
        guard !items.isEmpty else { return nil }
        let groups = Dictionary(grouping: items, by: \.group).sorted { $0.key < $1.key }
        let sections = groups.map { _, members in
            UIMenu(options: .displayInline, children: members.map { menuAction($0, named: name) })
        }
        return UIMenu(children: sections)
    }

    private func menuAction(_ item: ChromeState.MenuItem, named name: String) -> UIAction {
        var attributes: UIMenuElement.Attributes = []
        if item.destructive == true { attributes.insert(.destructive) }
        if item.disabled == true { attributes.insert(.disabled) }
        return UIAction(
            title: item.title,
            subtitle: item.subtitle,
            image: UIImage(systemName: item.symbol),
            attributes: attributes,
            state: item.checked == true ? .on : .off
        ) { [weak self] _ in
            self?.send(name + ":" + item.id)
        }
    }

    private func attach(_ menu: UIMenu?, to button: UIButton) {
        button.menu = menu
        button.showsMenuAsPrimaryAction = menu != nil
        button.preferredMenuElementOrder = .fixed
    }

    private func foldTabs(_ folded: Bool) {
        let changed = folded != compact
        compact = folded
        for item in tabItems {
            let selected = item.selectable && item.action == state?.tab
            tabButtons[item.action]?.isHidden = !shown(item) || (folded && !selected)
        }
        guard changed else { return }
        glidePress?.isEnabled = !folded
        stretchPin?.isActive = !folded
        compactPin?.isActive = folded
        guard !UIAccessibility.isReduceMotionEnabled else {
            host?.layoutIfNeeded()
            return
        }
        UIView.animate(springDuration: Measure.spring, bounce: Measure.bounce) {
            self.host?.layoutIfNeeded()
        }
    }

    private func moveSelection(to button: UIButton, animated: Bool) {
        NSLayoutConstraint.deactivate(selectionPins)
        selectionPins = [
            selection.leadingAnchor.constraint(equalTo: button.leadingAnchor),
            selection.trailingAnchor.constraint(equalTo: button.trailingAnchor),
            selection.topAnchor.constraint(equalTo: button.topAnchor),
            selection.bottomAnchor.constraint(equalTo: button.bottomAnchor),
        ]
        NSLayoutConstraint.activate(selectionPins)
        guard animated, !selection.frame.isEmpty, !UIAccessibility.isReduceMotionEnabled else {
            bar.layoutIfNeeded()
            return
        }
        UIView.animate(springDuration: Measure.spring, bounce: Measure.bounce) {
            self.bar.layoutIfNeeded()
        }
    }

    @objc private func glide(_ gesture: UILongPressGestureRecognizer) {
        let x = gesture.location(in: tabs).x
        switch gesture.state {
        case .began: liftLens(at: x)
        case .changed: follow(x)
        case .ended: dropLens(choosing: true)
        default: dropLens(choosing: false)
        }
    }

    private func liftLens(at x: CGFloat) {
        selectionFeedback.prepare()
        let start = selection.convert(selection.bounds, to: lens.superview)
        lens.bounds = CGRect(origin: .zero, size: start.size)
        lens.center = CGPoint(x: start.midX, y: start.midY)
        lens.isHidden = false
        lensSpring = Spring(value: start.midX)
        aimLens(at: x)
        startGliding()
        hover(tabIndex(at: x))
        let grow = UIAccessibility.isReduceMotionEnabled ? 1 : Measure.lensScale
        let lifted = CGRect(x: 0, y: 0, width: start.width * grow, height: start.height * grow)
        settle {
            self.lens.effect = self.lensGlass
            self.lens.bounds = lifted
            self.selection.alpha = 0
        }
    }

    private func startGliding() {
        lensLink?.invalidate()
        let link = CADisplayLink(target: self, selector: #selector(glideFrame(_:)))
        link.preferredFrameRateRange = CAFrameRateRange(
            minimum: Measure.lowestFrameRate,
            maximum: Measure.frameRate,
            preferred: Measure.frameRate
        )
        link.add(to: .main, forMode: .common)
        lensLink = link
    }

    @objc private func glideFrame(_ link: CADisplayLink) {
        let seconds = min(CGFloat(link.targetTimestamp - link.timestamp), Measure.longestFrame)
        lensSpring.step(toward: lensTarget, by: seconds)
        lens.center.x = lensSpring.value
        lens.transform = stretch(for: lensSpring.speed)
    }

    private func stretch(for speed: CGFloat) -> CGAffineTransform {
        guard !UIAccessibility.isReduceMotionEnabled else { return .identity }
        let amount = min(abs(speed) / Measure.stretchSpeed, 1) * Measure.lensStretch
        return CGAffineTransform(scaleX: 1 + amount, y: 1 - amount * Measure.lensSquash)
    }

    private func follow(_ x: CGFloat) {
        aimLens(at: x)
        let index = tabIndex(at: x)
        guard index != hovered else { return }
        selectionFeedback.selectionChanged()
        hover(index)
    }

    private var shownItems: [TabItem] {
        tabItems.filter(shown)
    }

    private func shown(_ item: TabItem) -> Bool {
        item.action != "ai" || state?.ai == true
    }

    private func dropLens(choosing: Bool) {
        guard let link = lensLink else { return }
        link.invalidate()
        lensLink = nil
        let chosen = shownItem(hovered)
        hover(nil)
        if choosing, let chosen, chosen.selectable, let button = tabButtons[chosen.action] {
            moveSelection(to: button, animated: false)
        }
        let target = selection.convert(selection.bounds, to: lens.superview)
        releaseLens(to: CGPoint(x: target.midX, y: target.midY))
        settle({
            self.lens.effect = nil
            self.lens.transform = .identity
            self.lens.bounds = CGRect(origin: .zero, size: target.size)
            self.selection.alpha = 1
        }, then: {
            self.lens.isHidden = self.hovered == nil
        })
        guard choosing, let chosen else { return }
        send(chosen.action)
    }

    private func releaseLens(to point: CGPoint) {
        let distance = point.x - lensSpring.value
        let push = distance == 0 ? 0 : min(max(lensSpring.speed / distance, 0), Measure.maxSpring)
        settle(push: push) { self.lens.center = point }
    }

    private func tabIndex(at x: CGFloat) -> Int {
        let count = shownItems.count
        let width = tabs.bounds.width / CGFloat(count)
        guard width > 0 else { return 0 }
        return min(max(Int(x / width), 0), count - 1)
    }

    private func aimLens(at x: CGFloat) {
        let width = tabs.bounds.width / CGFloat(shownItems.count)
        let inside = min(max(x, width / 2), tabs.bounds.width - width / 2)
        let reach = inside + (x - inside) * Measure.rubberBand
        lensTarget = tabs.convert(CGPoint(x: reach, y: 0), to: lens.superview).x
    }

    private func hover(_ index: Int?) {
        let previous = hovered
        hovered = index
        guard !UIAccessibility.isReduceMotionEnabled else { return }
        let grown = CGAffineTransform(scaleX: Measure.hoverScale, y: Measure.hoverScale)
        let leaving = shownButton(previous)
        let entering = shownButton(index)
        UIView.animate(springDuration: Measure.spring, bounce: Measure.bounce) {
            leaving?.transform = .identity
            entering?.transform = grown
        }
    }

    private func shownItem(_ index: Int?) -> TabItem? {
        let items = shownItems
        guard let index, items.indices.contains(index) else { return nil }
        return items[index]
    }

    private func shownButton(_ index: Int?) -> UIButton? {
        shownItem(index).flatMap { tabButtons[$0.action] }
    }

    private func settle(
        push: CGFloat = 0,
        _ changes: @escaping () -> Void,
        then finish: @escaping () -> Void = {}
    ) {
        guard !UIAccessibility.isReduceMotionEnabled else {
            UIView.animate(withDuration: Measure.fade, animations: changes) { _ in finish() }
            return
        }
        UIView.animate(
            springDuration: Measure.spring,
            bounce: Measure.bounce,
            initialSpringVelocity: push,
            animations: changes
        ) { _ in finish() }
    }

    private var typing: Bool {
        guard keyboardOpen, let host else { return false }
        return host.keyboardLayoutGuide.layoutFrame.height > host.safeAreaInsets.bottom
    }

    private func showBar() {
        let visible = state?.bar == true && !typing
        reveal(bar, barGlass, visible && !selecting)
        show(addButton, visible && !selecting)
        reveal(toolBar, toolGlass, visible && selecting)
    }

    private func reveal(_ view: UIVisualEffectView, _ glass: UIGlassEffect, _ visible: Bool) {
        if visible { view.isHidden = false }
        UIView.animate(withDuration: Measure.fade, animations: {
            view.effect = visible ? glass : nil
            view.contentView.alpha = visible ? 1 : 0
        }, completion: { _ in
            view.isHidden = view.contentView.alpha == 0
        })
    }

    private func show(_ view: UIView, _ visible: Bool) {
        if visible { view.isHidden = false }
        UIView.animate(withDuration: Measure.fade, animations: {
            view.alpha = visible ? 1 : 0
        }, completion: { _ in
            view.isHidden = view.alpha == 0
        })
    }

    private func pick(_ item: TabItem) {
        if compact {
            foldTabs(false)
            send("expand")
            return
        }
        if item.selectable, item.action != state?.tab {
            selectionFeedback.selectionChanged()
        }
        send(item.action)
    }

    private func create() {
        tapFeedback.impactOccurred()
        send("add")
    }

    private func send(_ action: String) {
        guard let notice else { return }
        action.withCString { notice($0) }
    }

    @objc private func keyboardShown(_ message: Notification) {
        let own = message.userInfo?[UIResponder.keyboardIsLocalUserInfoKey] as? Bool ?? true
        guard own else { return }
        keyboardOpen = true
        showBar()
    }

    @objc private func keyboardHidden() {
        keyboardOpen = false
        showBar()
    }

    @objc private func becameActive() {
        guard let waiting, let notice else { return showBar() }
        apply(waiting, notice)
    }

    @objc private func textSizeChanged() {
        refresh(animated: false)
    }

    func share(_ url: URL) {
        guard let scene = window?.windowScene else { return }
        let stage = openShareWindow(in: scene)
        let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
        sheet.completionWithItemsHandler = { [weak self] _, _, _, _ in
            try? FileManager.default.removeItem(at: url.deletingLastPathComponent())
            self?.closeShareWindow(stage)
        }
        sheet.popoverPresentationController?.sourceView = stage.rootViewController?.view
        stage.rootViewController?.present(sheet, animated: true)
    }

    func look(_ url: URL, folder: URL, title: String) {
        guard looking == nil, let scene = window?.windowScene else {
            try? FileManager.default.removeItem(at: folder)
            return
        }
        let stage = openShareWindow(in: scene)
        let file = LookedFile(url: url, folder: folder, title: title) { [weak self] in
            self?.closeShareWindow(stage)
            self?.looking = nil
        }
        looking = file
        let preview = QLPreviewController()
        preview.dataSource = file
        preview.delegate = file
        stage.rootViewController?.present(preview, animated: true)
    }

    private func openShareWindow(in scene: UIWindowScene) -> UIWindow {
        host?.endEditing(true)
        let stage = UIWindow(windowScene: scene)
        stage.rootViewController = UIViewController()
        stage.tintColor = Palette.tint
        stage.overrideUserInterfaceStyle = window?.overrideUserInterfaceStyle ?? .unspecified
        stage.isHidden = false
        shareWindow = stage
        return stage
    }

    private func closeShareWindow(_ stage: UIWindow) {
        stage.isHidden = true
        if shareWindow === stage { shareWindow = nil }
        host?.window?.makeKey()
    }
}

private final class LookedFile: NSObject, QLPreviewControllerDataSource, QLPreviewControllerDelegate {
    private let url: URL
    private let folder: URL
    private let title: String
    private let done: () -> Void

    init(url: URL, folder: URL, title: String, done: @escaping () -> Void) {
        self.url = url
        self.folder = folder
        self.title = title
        self.done = done
    }

    func numberOfPreviewItems(in controller: QLPreviewController) -> Int {
        1
    }

    func previewController(_ controller: QLPreviewController, previewItemAt index: Int) -> QLPreviewItem {
        LookedItem(url: url, title: title)
    }

    func previewControllerDidDismiss(_ controller: QLPreviewController) {
        try? FileManager.default.removeItem(at: folder)
        done()
    }
}

private final class LookedItem: NSObject, QLPreviewItem {
    let previewItemURL: URL?
    let previewItemTitle: String?

    init(url: URL, title: String) {
        previewItemURL = url
        previewItemTitle = title
    }
}

extension Chrome: UIGestureRecognizerDelegate {
    func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
        guard let pan = gestureRecognizer as? UIPanGestureRecognizer else { return false }
        return canSwipe(pan)
    }

    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldBeRequiredToFailBy otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        otherGestureRecognizer is UIPanGestureRecognizer && otherGestureRecognizer.view is UIScrollView
    }
}

@_cdecl("kladde_chrome_remember")
public func chromeRemember(_ key: UnsafePointer<CChar>) {
    let name = String(cString: key)
    let remember = { MainActor.assumeIsolated { Chrome.shared.remember(name) } }
    if Thread.isMainThread {
        remember()
    } else {
        DispatchQueue.main.sync(execute: remember)
    }
}

@_cdecl("kladde_chrome_update")
public func chromeUpdate(_ state: UnsafePointer<CChar>, _ notice: ChromeNotice) {
    let text = String(cString: state)
    DispatchQueue.main.async {
        guard let decoded = try? JSONDecoder().decode(ChromeState.self, from: Data(text.utf8)) else { return }
        Chrome.shared.apply(decoded, notice)
    }
}

@_cdecl("kladde_quicklook_show")
public func quickLookShow(
    _ path: UnsafePointer<CChar>,
    _ folder: UnsafePointer<CChar>,
    _ title: UnsafePointer<CChar>
) -> Bool {
    let url = URL(fileURLWithPath: String(cString: path))
    let place = URL(fileURLWithPath: String(cString: folder), isDirectory: true)
    let name = String(cString: title)
    guard url.path.hasPrefix(place.path + "/") else { return false }
    DispatchQueue.main.async {
        Chrome.shared.look(url, folder: place, title: name)
    }
    return true
}

@_cdecl("kladde_share_file")
public func shareFile(_ path: UnsafePointer<CChar>) {
    let url = URL(fileURLWithPath: String(cString: path))
    DispatchQueue.main.async {
        Chrome.shared.share(url)
    }
}
