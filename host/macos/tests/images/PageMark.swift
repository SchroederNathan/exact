extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    defer { window.orderOut(nil) }
    let auxiliary = ExactWindow(
      title: "Other", contentRect: window.frame, style: [.titled], named: false)
    auxiliary.titleVisibility = .hidden
    guard !auxiliary.reservesWindowButtons, window.reservesWindowButtons else {
      fatalError("only the named window reserves its buttons")
    }
    func until(_ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(6)
      while !ready() {
        if Date() > deadline {
          fatalError("timeout \(window.title) \(window.toolbar?.items.map(\.label) ?? [])")
        }
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func mark() -> NSImageView? {
      window.toolbar?.items.compactMap { $0.view as? NSImageView }.first
    }
    until { host.snapshot != nil }
    guard window.title == "Collection" else { fatalError("initial title \(window.title)") }
    until { mark()?.image != nil }
    guard let toolbar = window.toolbar, toolbar.allowsUserCustomization,
      let owner = toolbar.delegate as? MacToolbarHost
    else {
      fatalError("no page toolbar")
    }
    for step in 0...11 {
      if step > 0 {
        guard let button = toolbar.items.first(where: { $0.label == "Next" }),
          let action = button.action,
          NSApp.sendAction(action, to: button.target, from: button)
        else { fatalError("Next") }
        until {
          guard let scene = host.snapshot else { return false }
          return scene.order.contains { scene.text($0) == "Step \(step)" }
            && !macWindowImages(host).loader.hasPendingLoads
        }
      }
      if step == 3 {
        guard window.titleVisibility == .visible else { fatalError("preview reinstalled toolbar") }
        window.titleVisibility = .hidden
      }
      let hidden = [5, 7, 9, 11].contains(step)
      let item = toolbar.items.first { $0.view is NSImageView }
      guard window.titleVisibility == .hidden,
        item?.label == (hidden ? nil : step >= 4 ? "Books" : "Library"),
        window.title == "Collection", window.accessibilityTitle() == "Collection",
        mark()?.image?.size.width == (hidden ? nil : step == 1 ? 48 : 96)
      else {
        fatalError("step \(step), title \(window.title), width \(mark()?.image?.size.width ?? 0)")
      }
      if let item, let live = item.view as? NSImageView {
        window.layoutIfNeeded()
        guard owner.toolbarDefaultItemIdentifiers(toolbar).contains(item.itemIdentifier),
          let preview = owner.toolbar(
            toolbar, itemForItemIdentifier: item.itemIdentifier, willBeInsertedIntoToolbar: false),
          let copy = preview.view as? NSImageView, copy !== live, copy.image === live.image,
          copy.contentTintColor == .labelColor, !copy.isAccessibilityElement(),
          preview.label == item.label, live.window === window
        else { fatalError("missing or changed wordmark in the default set at step \(step)") }
      }
      // A toolbar installation would hide the title again when only the preview changes.
      if step == 2 { window.titleVisibility = .visible }
    }
  }
}
