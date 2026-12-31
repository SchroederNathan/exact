import AppKit

@inline(__always) private func macProjectSidebar<T>(_: T, _: NSWindow) -> Bool { false }

/// AppKit owns the title bar. The session fills the page below it unless it requests cover.
@MainActor final class MacSidebarPage: NSView {
  unowned let host: SessionView
  /// Set once the window has shown a sidebar. A constraint then keeps the page under the toolbar.
  private var tall = false
  private let minimumHeight: CGFloat
  private lazy var below = host.topAnchor.constraint(equalTo: safeAreaLayoutGuide.topAnchor)
  private lazy var behind = host.topAnchor.constraint(equalTo: topAnchor)

  init(_ page: SessionView, minimumHeight: CGFloat) {
    host = page
    self.minimumHeight = minimumHeight
    super.init(frame: page.frame)
    addSubview(page)
    page.translatesAutoresizingMaskIntoConstraints = false
    NSLayoutConstraint.activate([
      below, page.bottomAnchor.constraint(equalTo: self.bottomAnchor),
      page.leadingAnchor.constraint(equalTo: self.leadingAnchor),
      page.trailingAnchor.constraint(equalTo: self.trailingAnchor),
    ])
  }

  required init?(coder: NSCoder) { nil }

  /// AppKit puts the items of the toolbar beside the divider only over full-size content.
  func reachTop() {
    guard !tall, let window = host.window else { return }
    tall = true
    let frame = window.frame
    window.styleMask.insert(.fullSizeContentView)
    // An opening window loses the height of its title bar here. A page below it needs that height.
    if below.isActive { window.setContentSize(frame.size) }
    updateMinimum(window)
    window.keepTop(of: frame)
  }

  /// AppKit counts the toolbar as content once the sidebar reaches the title bar.
  fileprivate func titleBarInset(_ window: NSWindow) -> CGFloat {
    guard below.isActive, window.styleMask.contains(.fullSizeContentView) else { return 0 }
    return window.frame.height - window.contentLayoutRect.height
  }

  private func updateMinimum(_ window: NSWindow) {
    guard tall else { return }
    let height = minimumHeight + titleBarInset(window)
    guard window.contentMinSize.height != height else { return }
    window.contentMinSize.height = height
    if window.frame.height < window.minSize.height {
      window.setFrame(minimumFrame(window, window.frame), display: false)
    }
  }

  private func minimumFrame(_ window: NSWindow, _ original: NSRect) -> NSRect {
    var frame = original
    frame.origin.y = frame.maxY - window.minSize.height
    frame.size.height = window.minSize.height
    return frame
  }

  override func layout() {
    super.layout()
    if let window { updateMinimum(window) }
  }

  /// Places the page, and answers whether the window keeps its full-size content.
  func fit(_ window: NSWindow, cover: Bool) -> Bool {
    (cover ? below : behind).isActive = false
    (cover ? behind : below).isActive = true
    if tall {
      window.titlebarAppearsTransparent =
        cover || window.reservesWindowButtons || window.hasHiddenWindowButtons
    }
    updateMinimum(window)
    return tall
  }

  private static let items: [NSToolbarItem.Identifier] = [
    .toggleSidebar, .sidebarTrackingSeparator,
  ]
  private(set) weak var tracked: NSSplitView?
  var toolbarItems: [NSToolbarItem.Identifier]? { tracked == nil ? nil : Self.items }

  func track(_ split: NSSplitView?) {
    guard tracked !== split else { return }
    if tracked != nil {
      tracked = nil
      showButton(false)
    }
    if let split {
      tracked = split
      showButton(true)
      reachTop()
    }
  }

  private func showButton(_ shown: Bool) {
    guard let window = host.window else { return }
    let owner = MacToolbarHost.of(host)
    let projected = macProjectSidebar(owner, window)
    if !projected {
      for (index, item) in Self.items.enumerated() {
        if shown {
          owner.toolbar.insertItem(withItemIdentifier: item, at: index)
        } else {
          owner.toolbar.removeItem(at: 0)
        }
      }
    }
    let atMinimum = window.frame.height == window.minSize.height
    // An empty customized toolbar must still offer the palette.
    let visible = !owner.toolbar.items.isEmpty || (projected && !owner.items.isEmpty)
    showMacToolbar(window, owner.toolbar, visible) { before in
      updateMinimum(window)
      if atMinimum { before = minimumFrame(window, before) }
    }
  }
}

@MainActor private func sidebarPage(_ window: NSWindow) -> MacSidebarPage? {
  (window as? ExactWindow)?.sessionView?.superview as? MacSidebarPage
}

@MainActor func pageBesideSidebar(_ window: NSWindow) -> SessionView? {
  sidebarPage(window)?.host
}

@MainActor func macSidebarTitleBarInset(_ window: NSWindow) -> CGFloat {
  sidebarPage(window)?.titleBarInset(window) ?? 0
}

/// Whether a window with a sidebar keeps its full-size content when the page leaves the title bar.
@MainActor func keepsMacTitleBar(_ window: NSWindow, _ cover: Bool) -> Bool {
  sidebarPage(window)?.fit(window, cover: cover) ?? false
}

@MainActor func macPageBeside(_ window: NSWindow) -> NSView? { pageBesideSidebar(window) }

/// The toolbar items before those of the page, which begin at the divider of the sidebar.
func macSidebarItems(_ owner: MacToolbarHost) -> [NSToolbarItem.Identifier]? {
  MainActor.assumeIsolated {
    guard let host = owner.host, host.toolbarHostStorage === owner else { return nil }
    return (host.superview as? MacSidebarPage)?.toolbarItems
  }
}

/// AppKit makes the button by itself, but asks for the separator when it is inserted.
func macSidebarDivider(_ owner: MacToolbarHost, _ id: NSToolbarItem.Identifier) -> NSToolbarItem? {
  MainActor.assumeIsolated {
    guard id == .sidebarTrackingSeparator,
      let split = (owner.host?.superview as? MacSidebarPage)?.tracked
    else { return nil }
    return NSTrackingSeparatorToolbarItem(
      identifier: id, splitView: split, dividerIndex: 0)
  }
}
